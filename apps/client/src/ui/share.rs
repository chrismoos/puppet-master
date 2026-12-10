#[cfg(not(target_arch = "wasm32"))]
pub fn token_url(destination: &str, response: &serde_json::Value) -> Result<String, String> {
    let mut url = url::Url::parse(destination)
        .ok()
        .filter(|url| matches!(url.scheme(), "http" | "https"))
        .ok_or("Invalid share address")?;
    let token = response["token"]
        .as_str()
        .filter(|token| !token.is_empty() && response["expiresInMs"].is_number())
        .ok_or("Malformed share token response")?;
    url.query_pairs_mut().append_pair("fwd_token", token);
    Ok(url.into())
}

#[cfg(target_arch = "wasm32")]
pub async fn open(forward: (String, String)) -> Result<(), String> {
    use wasm_bindgen::prelude::*;

    #[wasm_bindgen]
    extern "C" {
        #[wasm_bindgen(js_namespace = pmClient, catch)]
        async fn openShare(id: String, destination: String) -> Result<JsValue, JsValue>;
    }

    openShare(forward.0, forward.1)
        .await
        .map(|_| ())
        .map_err(|error| {
            js_sys::Reflect::get(&error, &JsValue::from_str("message"))
                .ok()
                .and_then(|value| value.as_string())
                .unwrap_or_else(|| "Could not open share".into())
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scoped_token_preserves_query_and_fragment_and_rejects_malformed_responses() {
        let destination = "https://share.test/path?view=report#example";
        let url = token_url(
            destination,
            &serde_json::json!({"token":"a+b", "expiresInMs":1000}),
        )
        .unwrap();
        assert_eq!(
            url,
            "https://share.test/path?view=report&fwd_token=a%2Bb#example"
        );
        assert!(token_url(destination, &serde_json::json!({"token":""})).is_err());
        assert!(token_url(
            "javascript:alert(1)",
            &serde_json::json!({"token":"a", "expiresInMs":1000})
        )
        .is_err());
    }
}
