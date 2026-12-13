//! End-to-end bridge tests that need no 1Password account.
//!
//! `ValidateSecretReference` and `GeneratePassword` run entirely inside the
//! bundled native core; they take no client and contact no server. Exercises the
//! full path: Rust -> PyO3 thread -> vendored Python SDK -> uniffi core -> Rust.

use op_sdk_rust::types::{
    PasswordRecipe, PasswordRecipeMemorableInner, PasswordRecipePinInner, SeparatorType,
    WordListType,
};

fn bridge() -> op_sdk_rust_bridge::Bridge {
    op_sdk_rust_bridge::Bridge::new(op_sdk_rust_bridge::BridgeConfig::default())
        .expect("bridge starts")
}

async fn generate(recipe: PasswordRecipe) -> String {
    let bridge = bridge();
    // Stateless ops do not need authentication.
    let value = bridge
        .invoke(op_sdk_rust_bridge::Operation::stateless(
            "GeneratePassword",
            serde_json::json!({ "recipe": serde_json::to_value(&recipe).unwrap() }),
        ))
        .await
        .expect("generate_password");
    let parsed: serde_json::Value = serde_json::from_str(&value.json).unwrap();
    parsed["password"].as_str().unwrap().to_string()
}

#[tokio::test]
async fn generates_pin_of_requested_length() {
    let password = generate(PasswordRecipe::Pin {
        parameters: PasswordRecipePinInner { length: 6 },
    })
    .await;
    assert_eq!(password.len(), 6);
    assert!(password.chars().all(|c| c.is_ascii_digit()), "{password}");
}

#[tokio::test]
async fn generates_memorable_password() {
    let password = generate(PasswordRecipe::Memorable {
        parameters: PasswordRecipeMemorableInner {
            separator_type: SeparatorType::HYPHENS,
            capitalize: true,
            word_count: 4,
            word_list_type: WordListType::FULLWORDS,
        },
    })
    .await;
    assert!(password.split('-').count() == 4, "{password}");
}

#[tokio::test]
async fn validate_secret_reference_accepts_and_rejects() {
    let bridge = bridge();
    bridge
        .invoke(op_sdk_rust_bridge::Operation::stateless(
            "ValidateSecretReference",
            serde_json::json!({ "secret_reference": "op://vault/item/field" }),
        ))
        .await
        .expect("valid reference");

    let err = bridge
        .invoke(op_sdk_rust_bridge::Operation::stateless(
            "ValidateSecretReference",
            serde_json::json!({ "secret_reference": "not-a-reference" }),
        ))
        .await
        .expect_err("invalid reference");
    let text = err.to_string();
    assert!(text.contains("op://"), "{text}");
}

#[tokio::test]
async fn rejects_oversized_payload_before_crossing() {
    // 50 MiB + 1 payload of filler bytes.
    let big = "a".repeat(50 * 1024 * 1024 + 1);
    let bridge = bridge();
    let err = bridge
        .invoke(op_sdk_rust_bridge::Operation::stateless(
            "ValidateSecretReference",
            serde_json::json!({ "secret_reference": big }),
        ))
        .await
        .expect_err("oversized");
    assert!(err.to_string().contains("exceeds"), "{err}");
}
