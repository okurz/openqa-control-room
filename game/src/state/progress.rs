use super::*;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct JobProgress {
    pub job_id: u64,
    pub player: String,
    pub blind_cause: Cause,
    pub evidence: Evidence,
    pub evidence_mark: Option<EvidenceMark>,
    pub missing_reason: Option<MissingReason>,
    pub severity: Severity,
    pub screenshot: usize,
    pub show_needle: bool,
    pub log_source: usize,
    #[serde(default)]
    pub module: usize,
    #[serde(default)]
    pub step: usize,
    #[serde(default)]
    pub rating: RatingDraft,
}

#[derive(Debug, Default, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProgressStore {
    #[serde(default)]
    entries: BTreeMap<String, JobProgress>,
}

impl ProgressStore {
    fn key(player: &str, job_id: u64) -> String {
        format!("{player}|{job_id}")
    }

    pub fn get(&self, player: &str, job_id: u64) -> Option<&JobProgress> {
        self.entries.get(&Self::key(player, job_id))
    }

    pub fn insert(&mut self, progress: JobProgress) {
        self.entries
            .insert(Self::key(&progress.player, progress.job_id), progress);
    }

    pub fn remove(&mut self, player: &str, job_id: u64) {
        self.entries.remove(&Self::key(player, job_id));
    }

    pub fn load(path: &Path) -> Result<Self, String> {
        match fs::read_to_string(path) {
            Ok(text) => serde_json::from_str(&text).map_err(|error| error.to_string()),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(Self::default()),
            Err(error) => Err(error.to_string()),
        }
    }

    pub fn save(&self, path: &Path) -> Result<(), String> {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).map_err(|error| error.to_string())?;
        }
        let text = serde_json::to_string_pretty(self).map_err(|error| error.to_string())?;
        fs::write(path, format!("{text}\n")).map_err(|error| error.to_string())
    }
}

pub fn progress_sidecar_path(judgments: &Path) -> PathBuf {
    let mut value = judgments.as_os_str().to_owned();
    value.push(".progress.json");
    PathBuf::from(value)
}

impl JobProgress {
    pub(super) fn from_judge(job_id: u64, player: &str, judge: &JudgeState) -> Option<Self> {
        judge.revealed.as_ref()?;
        let session = &judge.session;
        Some(Self {
            job_id,
            player: player.to_string(),
            blind_cause: session.blind_cause()?,
            evidence: session.evidence()?,
            evidence_mark: session.evidence_mark(),
            missing_reason: session.missing_reason(),
            severity: session.severity()?,
            screenshot: judge.screenshot,
            show_needle: judge.show_needle,
            log_source: judge.log_source,
            module: judge.module,
            step: judge.step,
            rating: judge.rating.clone(),
        })
    }
}
