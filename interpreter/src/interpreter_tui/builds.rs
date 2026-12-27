//! Compile off the UI thread. Publish only complete binaries, never overwrite user files.
use super::ui::OutputLine;
use std::{
    io,
    path::PathBuf,
    thread::JoinHandle,
    time::{Duration, Instant},
};

#[derive(Default)]
pub(super) struct Builds {
    pub launch: Option<PathBuf>,
    run: bool,
    job: Option<JoinHandle<io::Result<(PathBuf, u64)>>>,
    started: Option<Instant>,
    pub last: Duration,
    pub bytes: Option<u64>,
    pub count: u64,
    pub errors: u64,
}

impl Builds {
    pub fn busy(&self) -> bool {
        self.job.is_some()
    }
    pub fn elapsed(&self) -> Duration {
        self.started.map_or(self.last, |t| t.elapsed())
    }
    pub fn start(&mut self, file: PathBuf, run: bool, level: u8) -> io::Result<()> {
        if self.busy() {
            return Err(io::Error::other("Сборка уже идёт"));
        }
        let mut cmd = crate::cli::sibling("kumir3-compiler")?;
        let job = std::thread::Builder::new().spawn(move || {
            let file = file.canonicalize()?;
            let dir = file
                .parent()
                .ok_or_else(|| io::Error::other("Требуется файл"))?;
            let work = tempfile::tempdir_in(dir)?;
            let binary = work
                .path()
                .join(format!("app{}", std::env::consts::EXE_SUFFIX));
            let result = cmd
                .arg(&file)
                .arg("-O")
                .arg(level.to_string())
                .arg("-o")
                .arg(&binary)
                .output()?;
            if !result.status.success() {
                let msg = String::from_utf8_lossy(&result.stderr);
                return Err(io::Error::other(format!(
                    "{} · {}",
                    result.status,
                    msg.trim()
                )));
            }
            let size = binary.metadata()?.len();
            for i in 0..1000 {
                let suffix = if i == 0 {
                    String::new()
                } else {
                    format!("-{i}")
                };
                let dest =
                    file.with_extension(format!("native{suffix}{}", std::env::consts::EXE_SUFFIX));
                match std::fs::hard_link(&binary, &dest) {
                    Ok(()) => return Ok((dest, size)),
                    Err(e) if e.kind() == io::ErrorKind::AlreadyExists => continue,
                    Err(e) => return Err(e),
                }
            }
            Err(io::Error::other("Нет свободного имени для сборки"))
        })?;
        self.run = run;
        self.job = Some(job);
        self.started = Some(Instant::now());
        self.bytes = None;
        Ok(())
    }
    pub fn poll(&mut self, out: &mut Vec<OutputLine>) {
        if !self.job.as_ref().is_some_and(JoinHandle::is_finished) {
            return;
        }
        self.last = self.elapsed();
        self.started = None;
        self.count += 1;
        match self
            .job
            .take()
            .unwrap()
            .join()
            .unwrap_or_else(|_| Err(io::Error::other("Сборка прервана")))
        {
            Ok((file, size)) => {
                if self.run {
                    self.launch = Some(file.clone())
                }
                self.bytes = Some(size);
                out.push(OutputLine::Success(format!(
                    "Собрано за {:.2?} · {size} Б",
                    self.last
                )));
                out.push(OutputLine::Normal(file.display().to_string()));
            }
            Err(e) => {
                self.errors += 1;
                out.extend(e.to_string().lines().map(|s| OutputLine::Error(s.into())));
            }
        }
    }
}
