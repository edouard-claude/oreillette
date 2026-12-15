// Parakeet TDT v3's supported languages are a subset of FluidAudio's hints.
const CODES: &str =
    "auto bg hr cs da nl en et fi fr de el hu it lv lt mt pl pt ro sk sl es sv ru uk";

pub fn parse(value: &str) -> Result<&'static str, String> {
    let normalized = value.trim().to_ascii_lowercase();
    CODES
        .split_ascii_whitespace()
        .find(|code| *code == normalized)
        .ok_or_else(|| format!("Invalid OREILLETTE_LANGUAGE. Expected one of: {CODES}"))
}

pub fn configured() -> Result<&'static str, String> {
    match std::env::var("OREILLETTE_LANGUAGE") {
        Ok(value) => parse(&value),
        Err(std::env::VarError::NotPresent) => Ok("auto"),
        Err(_) => Err("OREILLETTE_LANGUAGE must be UTF-8".into()),
    }
}

#[test]
fn validates_hints() {
    assert_eq!(parse(" EN ").as_deref(), Ok("en"));
    assert_eq!(parse("auto").as_deref(), Ok("auto"));
    assert_eq!(parse("el").as_deref(), Ok("el"));
    assert!(parse("xx").is_err());
    assert!(parse("").is_err());
}
