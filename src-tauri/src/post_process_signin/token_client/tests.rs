use super::*;
use crate::post_process_signin::test_support::*;
use std::sync::Arc;

#[tokio::test]
async fn the_token_client_does_not_follow_redirects() {
    let (elsewhere, elsewhere_seen) =
        serve(Arc::new(|_| ("200 OK".to_string(), "{}".to_string()))).await;
    let moved = format!("307 Temporary Redirect\r\nLocation: {elsewhere}/stolen");
    let (base, seen) = serve(Arc::new(move |_| (moved.clone(), "{}".to_string()))).await;
    let client = token_client().unwrap();
    let response = client
        .post(format!("{base}/api/accounts/oauth/token"))
        .body("refresh_token=secret")
        .send()
        .await
        .unwrap();
    assert_eq!(response.status().as_u16(), 307);
    assert_eq!(lines(&seen).len(), 1);
    assert!(
        lines(&elsewhere_seen).is_empty(),
        "the token went elsewhere"
    );
}
