use serde_json::Value;
#[derive(Debug, Clone, PartialEq)]
pub struct Failure {
    pub message: String,
    pub status: Option<u16>,
    pub detail: Option<Value>,
}
impl Failure {
    pub fn response(status: u16, value: &Value) -> Self {
        Self {
            message: value
                .get("error")
                .and_then(Value::as_str)
                .map(str::to_owned)
                .unwrap_or_else(|| format!("Controller refused the request ({status})")),
            status: Some(status),
            detail: value
                .get("detail")
                .filter(|value| !value.is_null())
                .cloned(),
        }
    }
}
impl From<String> for Failure {
    fn from(message: String) -> Self {
        Self {
            message,
            status: None,
            detail: None,
        }
    }
}
impl From<&str> for Failure {
    fn from(message: &str) -> Self {
        message.to_string().into()
    }
}
impl std::fmt::Display for Failure {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.message)
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn refused_setup_keeps_http_status_and_detail_without_mixing_them_into_the_message() {
        let detail = serde_json::json!({"attempt":"HEAD","status":403,"body":"refused","reason":"credentials rejected"});
        let failure = Failure::response(
            400,
            &serde_json::json!({"error":"Test refused","detail":detail}),
        );
        assert_eq!(failure.message, "Test refused");
        assert_eq!(failure.status, Some(400));
        assert_eq!(failure.detail, Some(detail));
        assert_eq!(Failure::from("Disconnected").detail, None);
        assert_eq!(
            Failure::response(503, &Value::Null).message,
            "Controller refused the request (503)"
        );
    }
}
