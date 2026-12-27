//! Explicit fork-provided model pin. This is intentionally separate from the
//! signed upstream model registry. No user-supplied repository or URL is used.
use crate::{Error, Result};

pub const FORK_MODEL_ID: &str = "fork-u8500";
const MODEL_ID_IN_MANIFEST: &str = "barlo-own-u8500-test";
const HF_ORIGIN: &str = "https://huggingface.co";

#[derive(Clone, Copy, Debug)]
pub struct PinnedForkModel<'a> {
    pub repo: &'a str,
    pub commit: &'a str,
    pub manifest_sha256: &'a str,
    pub manifest_bytes: u64,
    pub weights_sha256: &'a str,
    pub weights_bytes: u64,
}

// Owner-authorized public model, independently verified against both raw
// Hugging Face files at this immutable commit. Never use main/latest.
const PIN: Option<PinnedForkModel<'static>> = Some(PinnedForkModel {
    repo: "AkselM-O/barlo-u8500",
    commit: "6516dbe900fde6ae273053adeb817d532d5b7948",
    manifest_sha256: "7a5f62a584b351ed70dc12e666baeb5ac64ade339ea22aa869fd3becb81e8cab",
    manifest_bytes: 26462,
    weights_sha256: "c68c9f769da1505899b28336d4b237bee415f85e03b814bdafb90aa0273bf7e0",
    weights_bytes: 67412580,
});

pub fn pinned_fork_model() -> Option<PinnedForkModel<'static>> {
    PIN
}

impl PinnedForkModel<'_> {
    pub fn display_name(&self) -> &'static str {
        "Barlo own u8500 (fork model)"
    }
    pub fn revision(&self) -> String {
        format!("hf-{}", self.commit)
    }
    pub fn source_url(&self) -> String {
        format!("{HF_ORIGIN}/{}/tree/{}", self.repo, self.commit)
    }
    pub(crate) fn validate(&self) -> Result<()> {
        let component = |s: &str| {
            !s.is_empty()
                && s.len() <= 96
                && s != "."
                && s != ".."
                && !s.contains("..")
                && s.bytes()
                    .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'-' | b'_' | b'.'))
        };
        let mut parts = self.repo.split('/');
        let repo_ok = parts.next().is_some_and(component)
            && parts.next().is_some_and(component)
            && parts.next().is_none();
        let hex = |s: &str, n| {
            s.len() == n
                && s.bytes()
                    .all(|c| c.is_ascii_digit() || (b'a'..=b'f').contains(&c))
        };
        if !repo_ok
            || !hex(self.commit, 40)
            || !hex(self.manifest_sha256, 64)
            || !hex(self.weights_sha256, 64)
            || self.manifest_bytes == 0
            || self.manifest_bytes > super::MAX_MODEL_JSON_BYTES
            || self.weights_bytes == 0
            || self.weights_bytes > 1_000_000_000
        {
            return Err(Error::Model(
                "Invalid immutable fork model descriptor".into(),
            ));
        }
        Ok(())
    }
    pub(crate) fn urls(&self) -> Result<(String, String)> {
        self.urls_with_base(HF_ORIGIN)
    }
    // Only tests use a loopback substitute for the fixed production HTTPS origin.
    pub(super) fn urls_with_base(&self, base: &str) -> Result<(String, String)> {
        self.validate()?;
        let prefix = format!("{base}/{}/resolve/{}", self.repo, self.commit);
        Ok((
            format!("{prefix}/model.json"),
            format!("{prefix}/model.safetensors"),
        ))
    }
    pub(crate) fn validate_manifest(&self, bytes: &[u8]) -> Result<crate::compat::ModelManifest> {
        let manifest = crate::compat::ModelManifest::parse_bytes(bytes)?;
        let value: serde_json::Value = serde_json::from_slice(bytes)?;
        if manifest.format != crate::compat::FORMAT_V5
            || value["model_id"].as_str() != Some(MODEL_ID_IN_MANIFEST)
            || value["safetensors"]["file"].as_str() != Some("model.safetensors")
            || value["safetensors"]["sha256"].as_str() != Some(self.weights_sha256)
            || value["safetensors"]["bytes"].as_u64() != Some(self.weights_bytes)
        {
            return Err(Error::Model(
                "Fork model manifest identity or weight pin mismatch".into(),
            ));
        }
        Ok(manifest)
    }
}
