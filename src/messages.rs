//! Every line the kit prints. A new language is one function from [`Msg`] to text.

use std::io::Write;

/// Something the kit tells the person at the terminal.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
#[allow(missing_docs)] // The English text of each one is its documentation.
pub enum Msg {
    Help {
        app: String,
        services: String,
    },
    ToolHelp,
    UnknownCommand(String),
    UnknownService(String),
    UnknownLanguage {
        given: String,
        available: String,
    },
    MissingValue(String),
    NeedLinux,
    NeedSystemd,
    NeedRoot,
    NoUpdateSource,
    BadPublicKey,
    BadSecretKey,
    BadVersion(String),
    Io {
        path: String,
        detail: String,
    },
    CommandFailed {
        command: String,
        detail: String,
    },
    HttpsOnly(String),
    DownloadFailed {
        url: String,
        detail: String,
    },
    BadSignature,
    BadRelease(String),
    WrongApp {
        expected: String,
        found: String,
    },
    WrongTarget {
        expected: String,
        found: String,
    },
    BadChecksum(String),
    MissingExecutable(String),
    NotInstalled(String),
    AlreadyInstalled {
        app: String,
        version: String,
    },
    UpToDate(String),
    NotNewer {
        current: String,
        offered: String,
    },
    Busy,
    Downloading(String),
    Stopping,
    Snapshot,
    Switching(String),
    Starting,
    WaitingHealthy(u64),
    ServiceDown(String),
    HealthFailed {
        url: String,
        detail: String,
    },
    Installed {
        app: String,
        version: String,
        config: String,
        data: String,
    },
    InstalledUnhealthy {
        app: String,
        config: String,
    },
    Updated {
        from: String,
        to: String,
    },
    Interrupted {
        from: String,
        to: String,
    },
    RollingBack(String),
    RolledBack(String),
    RollbackFailed {
        app: String,
        state: String,
    },
    FailedDataKept(String),
    Uninstalled {
        app: String,
        kept: String,
    },
    Version(String),
    ServiceState {
        service: String,
        state: String,
    },
    ServiceFailed {
        service: String,
        detail: String,
    },
    KeyCreated {
        file: String,
        public: String,
    },
    Packed {
        version: String,
        dir: String,
    },
}

/// A translation. Returning `None` falls back to English, so a language may be partial
/// and keeps compiling when a new message is added.
pub type Translate = fn(&Msg) -> Option<String>;

pub(crate) fn en(m: &Msg) -> String {
    use Msg::*;
    match m {
        Help { app, services } => format!(
            "Usage: {app} <command> [--lang <code>]

  install [--from <folder|https URL>]   install on this server and start
  update  [--from <folder|https URL>]   update; goes back by itself if the new version is not healthy
  status                                installed version and services
  uninstall                             remove the program, keep data and settings
  run <service>                         run one service in the foreground ({services})"
        ),
        ToolHelp => "Usage: onprem-kit <command> [--lang <code>]

  keygen <file>          create a signing key and print its public half
  pack <folder> <out>    build a signed release from a folder
       --app <name> --version <x.y.z> --key <file> [--arch x86_64|aarch64]"
            .into(),
        UnknownCommand(c) => format!("unknown command or option: {c}"),
        UnknownService(s) => format!("no such service: {s}"),
        UnknownLanguage { given, available } => format!("language {given} is not available (available: {available})"),
        MissingValue(f) => format!("missing value: {f}"),
        NeedLinux => "this command only works on Linux".into(),
        NeedSystemd => "systemd is not running on this server".into(),
        NeedRoot => "administrator rights are needed (sudo)".into(),
        NoUpdateSource => "no update address is configured; a folder can be given with --from".into(),
        BadPublicKey => "the public key built into this program is not valid".into(),
        BadSecretKey => "the signing key file is not valid".into(),
        BadVersion(v) => format!("not a valid version: {v}"),
        Io { path, detail } => format!("{path}: {detail}"),
        CommandFailed { command, detail } => format!("command failed: {command}\n{detail}"),
        HttpsOnly(u) => format!("only https addresses are accepted: {u}"),
        DownloadFailed { url, detail } => format!("could not download {url}: {detail}"),
        BadSignature => "the release is not signed with the expected key; nothing was changed".into(),
        BadRelease(d) => format!("the release file cannot be read: {d}"),
        WrongApp { expected, found } => format!("this release is for {found}, not {expected}"),
        WrongTarget { expected, found } => format!("this release is for {found}, this server is {expected}"),
        BadChecksum(f) => format!("{f} is damaged or incomplete; nothing was changed"),
        MissingExecutable(f) => format!("the release has no {f} program"),
        NotInstalled(a) => format!("{a} is not installed"),
        AlreadyInstalled { app, version } => format!("{app} {version} is already installed; checking services"),
        UpToDate(v) => format!("{v} is the latest version"),
        NotNewer { current, offered } => format!("going back from {current} to {offered} is refused: data may already be in the newer format"),
        Busy => "another install or update is running".into(),
        Downloading(v) => format!("Downloading and verifying {v}"),
        Stopping => "Stopping services".into(),
        Snapshot => "Copying data".into(),
        Switching(v) => format!("Switching to {v}"),
        Starting => "Starting services".into(),
        WaitingHealthy(s) => format!("Health check (up to {s} s)"),
        ServiceDown(s) => format!("{s} is not running steadily; details: journalctl -u {s}"),
        HealthFailed { url, detail } => format!("{url} is not healthy: {detail}"),
        Installed { app, version, config, data } => format!("{app} {version} is installed.\n  settings: {config}\n  data:     {data}"),
        InstalledUnhealthy { app, config } => format!("{app} is installed but not healthy. After correcting {config}, `{app} install` can be run again."),
        Updated { from, to } => format!("Updated: {from} -> {to}"),
        Interrupted { from, to } => format!("The earlier update {from} -> {to} was interrupted; finishing it first"),
        RollingBack(v) => format!("Going back to {v}"),
        RolledBack(v) => format!("the update failed; {v} is running again with its data"),
        RollbackFailed { app, state } => format!("the update failed and going back could not be completed. Data is in {state}. `{app} update` can be run again to retry."),
        FailedDataKept(p) => format!("Data written by the failed version was kept in {p}"),
        Uninstalled { app, kept } => format!("{app} was removed. Kept: {kept}"),
        Version(v) => format!("version: {v}"),
        ServiceState { service, state } => format!("{service}: {state}"),
        ServiceFailed { service, detail } => format!("{service} stopped with an error: {detail}"),
        KeyCreated { file, public } => format!("Signing key: {file} (keep it secret and backed up; without it no update can be released)\nPublic key:  {public}"),
        Packed { version, dir } => format!("{version} is ready in {dir}"),
    }
}

pub(crate) fn tr(m: &Msg) -> String {
    use Msg::*;
    match m {
        Help { app, services } => format!(
            "Kullanım: {app} <komut> [--lang <kod>]

  install [--from <klasör|https adresi>]   bu sunucuya kurar ve başlatır
  update  [--from <klasör|https adresi>]   günceller; yeni sürüm sağlıklı değilse kendiliğinden geri döner
  status                                   kurulu sürüm ve servisler
  uninstall                                programı kaldırır, veri ve ayarlar kalır
  run <servis>                             tek bir servisi ön planda çalıştırır ({services})"
        ),
        ToolHelp => "Kullanım: onprem-kit <komut> [--lang <kod>]

  keygen <dosya>           imza anahtarı oluşturur, açık anahtarı yazar
  pack <klasör> <çıktı>    klasörden imzalı sürüm hazırlar
       --app <ad> --version <x.y.z> --key <dosya> [--arch x86_64|aarch64]"
            .into(),
        UnknownCommand(c) => format!("bilinmeyen komut ya da seçenek: {c}"),
        UnknownService(s) => format!("böyle bir servis yok: {s}"),
        UnknownLanguage { given, available } => format!("{given} dili yok (kullanılabilir diller: {available})"),
        MissingValue(f) => format!("değer eksik: {f}"),
        NeedLinux => "bu komut yalnızca Linux'ta çalışır".into(),
        NeedSystemd => "bu sunucuda systemd çalışmıyor".into(),
        NeedRoot => "yönetici yetkisi gerekiyor (sudo)".into(),
        NoUpdateSource => "güncelleme adresi tanımlı değil; --from ile bir klasör verilebilir".into(),
        BadPublicKey => "programın içindeki açık anahtar geçerli değil".into(),
        BadSecretKey => "imza anahtarı dosyası geçerli değil".into(),
        BadVersion(v) => format!("geçerli bir sürüm değil: {v}"),
        Io { path, detail } => format!("{path}: {detail}"),
        CommandFailed { command, detail } => format!("komut başarısız oldu: {command}\n{detail}"),
        HttpsOnly(u) => format!("yalnızca https adresleri kabul edilir: {u}"),
        DownloadFailed { url, detail } => format!("{url} indirilemedi: {detail}"),
        BadSignature => "sürüm beklenen anahtarla imzalanmamış; hiçbir şey değiştirilmedi".into(),
        BadRelease(d) => format!("sürüm dosyası okunamadı: {d}"),
        WrongApp { expected, found } => format!("bu sürüm {expected} için değil, {found} için hazırlanmış"),
        WrongTarget { expected, found } => format!("bu sürüm {found} için hazırlanmış, bu sunucu {expected}"),
        BadChecksum(f) => format!("{f} bozuk ya da eksik; hiçbir şey değiştirilmedi"),
        MissingExecutable(f) => format!("sürümün içinde {f} programı yok"),
        NotInstalled(a) => format!("{a} kurulu değil"),
        AlreadyInstalled { app, version } => format!("{app} {version} zaten kurulu; servisler kontrol ediliyor"),
        UpToDate(v) => format!("{v} en güncel sürüm"),
        NotNewer { current, offered } => format!("{current} sürümünden {offered} sürümüne dönüş reddedildi: veriler yeni biçimde olabilir"),
        Busy => "başka bir kurulum ya da güncelleme sürüyor".into(),
        Downloading(v) => format!("{v} indiriliyor ve doğrulanıyor"),
        Stopping => "Servisler durduruluyor".into(),
        Snapshot => "Veriler kopyalanıyor".into(),
        Switching(v) => format!("{v} sürümüne geçiliyor"),
        Starting => "Servisler başlatılıyor".into(),
        WaitingHealthy(s) => format!("Sağlık kontrolü (en çok {s} sn)"),
        ServiceDown(s) => format!("{s} kararlı çalışmıyor; ayrıntılar: journalctl -u {s}"),
        HealthFailed { url, detail } => format!("{url} sağlıklı değil: {detail}"),
        Installed { app, version, config, data } => format!("{app} {version} kuruldu.\n  ayarlar: {config}\n  veriler: {data}"),
        InstalledUnhealthy { app, config } => format!("{app} kuruldu ama sağlıklı değil. {config} düzeltildikten sonra `{app} install` yeniden çalıştırılabilir."),
        Updated { from, to } => format!("Güncellendi: {from} -> {to}"),
        Interrupted { from, to } => format!("Önceki {from} -> {to} güncellemesi yarıda kalmış; önce o tamamlanıyor"),
        RollingBack(v) => format!("{v} sürümüne geri dönülüyor"),
        RolledBack(v) => format!("güncelleme başarısız oldu; {v} kendi verileriyle yeniden çalışıyor"),
        RollbackFailed { app, state } => format!("güncelleme başarısız oldu ve geri dönüş tamamlanamadı. Veriler {state} içinde. `{app} update` ile yeniden denenebilir."),
        FailedDataKept(p) => format!("Başarısız sürümün yazdığı veriler {p} içinde saklandı"),
        Uninstalled { app, kept } => format!("{app} kaldırıldı. Kalanlar: {kept}"),
        Version(v) => format!("sürüm: {v}"),
        ServiceState { service, state } => format!("{service}: {state}"),
        ServiceFailed { service, detail } => format!("{service} hatayla durdu: {detail}"),
        KeyCreated { file, public } => format!("İmza anahtarı: {file} (gizli tutulmalı ve yedeklenmeli; kaybolursa güncelleme yayınlanamaz)\nAçık anahtar:  {public}"),
        Packed { version, dir } => format!("{version} hazır: {dir}"),
    }
}

/// The languages a program speaks and the one in use.
#[derive(Clone)]
pub(crate) struct Ui {
    languages: Vec<(String, Translate)>,
    current: usize,
}

impl Ui {
    pub fn new() -> Self {
        Self {
            languages: vec![
                ("en".into(), |m| Some(en(m))),
                ("tr".into(), |m| Some(tr(m))),
            ],
            current: 0,
        }
    }

    /// Adds a language, or replaces one with the same code.
    pub fn add(&mut self, code: &str, translate: Translate) {
        let code = normalize(code);
        match self.find(&code) {
            Some(i) if self.languages[i].0 == code => self.languages[i].1 = translate,
            _ => self.languages.push((code, translate)),
        }
    }

    /// `pt_BR.UTF-8` matches `pt-br`, then `pt`.
    fn find(&self, locale: &str) -> Option<usize> {
        let code = normalize(locale);
        let base = code.split('-').next().unwrap_or_default();
        let at = |c: &str| self.languages.iter().position(|(l, _)| l == c);
        at(&code).or_else(|| at(base))
    }

    pub fn select(&mut self, locale: &str) -> Result<(), Msg> {
        self.current = self.find(locale).ok_or_else(|| Msg::UnknownLanguage {
            given: locale.into(),
            available: self
                .languages
                .iter()
                .map(|(c, _)| c.as_str())
                .collect::<Vec<_>>()
                .join(", "),
        })?;
        Ok(())
    }

    /// POSIX order: the first variable that is set decides, even when we do not speak it.
    pub fn select_from_env(&mut self, get: impl Fn(&str) -> Option<String>) {
        let locale = ["LC_ALL", "LC_MESSAGES", "LANG"]
            .into_iter()
            .filter_map(get)
            .find(|v| !v.is_empty());
        if let Some(i) = locale.and_then(|l| self.find(&l)) {
            self.current = i;
        }
    }

    pub fn code(&self) -> &str {
        &self.languages[self.current].0
    }

    pub fn text(&self, m: &Msg) -> String {
        (self.languages[self.current].1)(m).unwrap_or_else(|| en(m))
    }

    pub fn say(&self, m: &Msg) {
        // Not println!: it panics when the terminal is gone, which would stop an update half way.
        let _ = writeln!(std::io::stdout(), "{}", self.text(m));
    }

    pub fn error(&self, m: &Msg) {
        let _ = writeln!(std::io::stderr(), "! {}", self.text(m));
    }
}

fn normalize(locale: &str) -> String {
    locale
        .split(['.', '@'])
        .next()
        .unwrap_or_default()
        .replace('_', "-")
        .to_lowercase()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn env(vars: &'static [(&'static str, &'static str)]) -> impl Fn(&str) -> Option<String> {
        move |k| {
            vars.iter()
                .find(|(n, _)| *n == k)
                .map(|(_, v)| v.to_string())
        }
    }

    #[test]
    fn language_comes_from_the_environment() {
        let mut ui = Ui::new();
        ui.select_from_env(env(&[("LANG", "tr_TR.UTF-8")]));
        assert_eq!(ui.code(), "tr");
        let mut ui = Ui::new();
        ui.select_from_env(env(&[("LC_ALL", "en_US.UTF-8"), ("LANG", "tr_TR.UTF-8")]));
        assert_eq!(ui.code(), "en");
        // A bare server (LANG=C) keeps the default the developer chose.
        let mut ui = Ui::new();
        ui.select("tr").unwrap();
        ui.select_from_env(env(&[("LANG", "C.UTF-8")]));
        assert_eq!(ui.code(), "tr");
    }

    #[test]
    fn a_partial_language_falls_back_to_english() {
        let mut ui = Ui::new();
        ui.add("de", |m| match m {
            Msg::Starting => Some("Dienste werden gestartet".into()),
            _ => None,
        });
        ui.select("de_AT").unwrap();
        assert_eq!(ui.text(&Msg::Starting), "Dienste werden gestartet");
        assert_eq!(ui.text(&Msg::Stopping), "Stopping services");
        assert!(matches!(ui.select("fr"), Err(Msg::UnknownLanguage { .. })));
    }

    #[test]
    fn a_regional_variant_does_not_replace_its_base() {
        let mut ui = Ui::new();
        ui.add("en-GB", |_| Some("GB".into()));
        ui.select("en").unwrap();
        assert_eq!(ui.text(&Msg::Starting), "Starting services");
        ui.select("en_GB.UTF-8").unwrap();
        assert_eq!(ui.text(&Msg::Starting), "GB");
    }
}
