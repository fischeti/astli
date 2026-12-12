//! The crypto behind fetching over HTTPS. rustls, through reqwest, takes the
//! process's provider and panics without one, so a fetch installs it first.

use rustls::crypto::CryptoProvider;

#[cfg(not(any(feature = "graviola", feature = "aws-lc-rs")))]
compile_error!("fetching over HTTPS needs a provider: enable `graviola` or `aws-lc-rs`");

#[cfg(all(
    feature = "graviola",
    not(feature = "aws-lc-rs"),
    not(any(target_arch = "x86_64", target_arch = "aarch64"))
))]
compile_error!("graviola runs on x86_64 and aarch64 alone: enable `aws-lc-rs` here");

/// Installs the provider this build chose, or says why this CPU cannot run
/// it. Installing fails only once one is in place, which is fine.
pub(crate) fn install() -> Result<(), String> {
    let _ = provider()?.install_default();
    Ok(())
}

#[cfg(feature = "aws-lc-rs")]
fn provider() -> Result<CryptoProvider, String> {
    Ok(rustls::crypto::aws_lc_rs::default_provider())
}

/// Graviola asserts the instructions it needs on its first call, which would
/// panic in the middle of a fetch; checking them first turns that into an
/// error that says what to do instead.
#[cfg(all(feature = "graviola", not(feature = "aws-lc-rs")))]
fn provider() -> Result<CryptoProvider, String> {
    let missing: Vec<&str> = (needs().into_iter())
        .filter_map(|(name, has)| (!has).then_some(name))
        .collect();
    match missing.is_empty() {
        true => Ok(rustls_graviola::default_provider()),
        false => Err(format!(
            "this CPU lacks {}, which HTTPS needs here; astli built with the `aws-lc-rs` feature runs without",
            missing.join(", ")
        )),
    }
}

/// The instructions graviola requires, and whether this CPU has each.
#[cfg(all(feature = "graviola", not(feature = "aws-lc-rs")))]
fn needs() -> Vec<(&'static str, bool)> {
    #[cfg(target_arch = "x86_64")]
    {
        use std::arch::is_x86_feature_detected as has;
        vec![
            ("adx", has!("adx")),
            ("aes", has!("aes")),
            ("avx", has!("avx")),
            ("avx2", has!("avx2")),
            ("bmi1", has!("bmi1")),
            ("pclmulqdq", has!("pclmulqdq")),
        ]
    }
    #[cfg(target_arch = "aarch64")]
    {
        use std::arch::is_aarch64_feature_detected as has;
        vec![
            ("aes", has!("aes")),
            ("neon", has!("neon")),
            ("pmull", has!("pmull")),
            ("sha2", has!("sha2")),
        ]
    }
}
