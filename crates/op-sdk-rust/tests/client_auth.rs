//! Authentication-path tests that need no live account.
//!
//! A syntactically invalid service account token is rejected by the bundled core
//! with a specific message; this proves the full pipeline (builder -> bridge ->
//! Python `Client.authenticate` -> uniffi `init_client`) is wired correctly.

#[tokio::test]
async fn invalid_token_is_rejected_by_the_core() {
    let result = op_sdk_rust::Client::builder()
        .auth(op_sdk_rust::Auth::ServiceAccount("not-a-real-token".into()))
        .integration("op-sdk-rust-tests", "1.0.1")
        .build()
        .await;

    let err = result.err().expect("invalid token must fail");
    let text = err.to_string();
    assert!(
        text.contains("service account token"),
        "unexpected error: {text}"
    );
}

#[tokio::test]
async fn empty_auth_is_rejected_before_python() {
    let result = op_sdk_rust::Client::builder().build().await;
    let err = result.err().expect("missing auth must fail");
    assert!(
        err.to_string().contains("no authentication method"),
        "{err}"
    );
}
