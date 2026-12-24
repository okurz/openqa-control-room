use ocr_core::Error;

#[test]
fn displays_every_error_variant() {
    assert!(
        Error::Io(std::io::Error::other("disk"))
            .to_string()
            .contains("disk")
    );
    let json_error = serde_json::from_str::<serde_json::Value>("{").unwrap_err();
    assert!(Error::from(json_error).to_string().contains("JSON error"));
    assert_eq!(
        Error::Http("status 500".to_string()).to_string(),
        "HTTP error: status 500"
    );
    assert!(
        Error::MissingCredentials {
            host: "o3".to_string()
        }
        .to_string()
        .contains("no API key")
    );
    assert!(
        Error::InvalidInput("bad".to_string())
            .to_string()
            .contains("bad")
    );
    let io = Error::from(std::io::Error::other("x"));
    assert!(matches!(io, Error::Io(_)));
}
