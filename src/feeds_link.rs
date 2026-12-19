//! 텔레그램 계정 연결: 사용자가 로그인한 계정에서 구독 중인 공개 채널을 불러온다.
//!
//! 로그인은 텔레그램 API(MTProto)로 한다. 사용자가 my.telegram.org에서 받은 API ID와
//! API hash, 휴대전화 번호, 인증 코드(필요하면 2단계 인증 비밀번호)를 차례로 넣는다.
//! 로그인한 세션(데이터센터 주소와 인증 키)은 데이터 폴더의 `telegram-account.json`에만
//! 두며 작업 공간 DB와 백업에는 넣지 않는다. 전화번호, API hash, 비밀번호는 저장하지 않는다.
//! 불러온 채널은 공개 주소(@이름)로 구독 목록에 더해지고 글은 기존처럼 웹 미리보기에서 받는다.
use crate::feeds::{Platform, Source};
use base64::Engine as _;
use chrono::{DateTime, Utc};
use eframe::egui;
use grammers_client::{
    peer::Peer,
    session::{storages::MemorySession, types::DcOption, Session as _, SessionData},
    Client, InvocationError, SenderPool, SignInError,
};
use serde::{Deserialize, Serialize};
use std::{
    path::{Path, PathBuf},
    sync::{mpsc, Arc},
    time::{Duration, Instant},
};
use tokio::sync::mpsc::{unbounded_channel, UnboundedReceiver, UnboundedSender};

/// How often a linked account is checked for newly followed channels.
const SYNC: Duration = Duration::from_secs(6 * 60 * 60);
/// Wait before trying again after a failed check.
const RETRY: Duration = Duration::from_secs(10 * 60);
/// Longest wait for one answer from Telegram.
const ANSWER: Duration = Duration::from_secs(40);
/// Longest wait for the user to type a code or password.
const TYPING: Duration = Duration::from_secs(15 * 60);

/// One datacenter the session has a key for.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
struct StoredDc {
    id: i32,
    ipv4: String,
    ipv6: String,
    /// The 256-byte authorization key, base64.
    key: String,
}

/// What is kept on disk for a linked account.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(default)]
pub(crate) struct Account {
    /// Name shown for the linked account.
    pub name: String,
    api_id: i32,
    home_dc: i32,
    dcs: Vec<StoredDc>,
    /// When the followed channels were last read.
    pub synced: Option<DateTime<Utc>>,
    /// Public channels found at the last read.
    pub channels: usize,
    /// Channels without a public address, which cannot be read on the web.
    pub private: usize,
}

impl Account {
    fn from_session(session: &MemorySession, api_id: i32, name: String) -> Self {
        let home_dc = session.home_dc_id().unwrap_or(2);
        let dcs = (1..=5)
            .filter_map(|id| session.dc_option(id).ok().flatten())
            .filter_map(|option| {
                let key = option.auth_key?;
                Some(StoredDc {
                    id: option.id,
                    ipv4: option.ipv4.to_string(),
                    ipv6: option.ipv6.to_string(),
                    key: base64::engine::general_purpose::STANDARD.encode(key),
                })
            })
            .collect();
        Self {
            name,
            api_id,
            home_dc,
            dcs,
            ..Self::default()
        }
    }

    /// The session to sign requests with, or `None` when the stored keys are unreadable.
    fn session(&self) -> Option<MemorySession> {
        let mut data = SessionData {
            home_dc: self.home_dc,
            ..SessionData::default()
        };
        for stored in &self.dcs {
            let key = base64::engine::general_purpose::STANDARD
                .decode(&stored.key)
                .ok()?;
            let option = DcOption {
                id: stored.id,
                ipv4: stored.ipv4.parse().ok()?,
                ipv6: stored.ipv6.parse().ok()?,
                auth_key: Some(key.try_into().ok()?),
            };
            data.dc_options.insert(stored.id, option);
        }
        data.dc_options
            .get(&self.home_dc)
            .is_some_and(|option| option.auth_key.is_some())
            .then(|| MemorySession::from(data))
    }
}

/// Where the linking is.
#[derive(Debug, Clone, PartialEq, Default)]
pub(crate) enum Stage {
    /// No account linked; the form asks for the API values and phone number.
    #[default]
    Off,
    /// Asking Telegram for a login code.
    Starting,
    /// Waiting for the code Telegram sent.
    Code,
    /// Waiting for the two-step verification password, with its hint.
    Password(Option<String>),
    /// Signed in or linked: reading the followed channels.
    Syncing,
    /// Linked and idle.
    Linked,
}

/// Why a step failed, in words the page can show.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Problem {
    Network,
    ApiId,
    Phone,
    BadCode,
    CodeExpired,
    BadPassword,
    SignUp,
    /// Too many tries: seconds to wait, when Telegram says.
    Flood(Option<u32>),
    /// The stored login no longer works (signed out elsewhere).
    Expired,
    /// Telegram refused for another reason, by its error name.
    Refused(String),
}

impl Problem {
    pub fn message(&self, en: bool) -> String {
        match self {
            Problem::Network => if en {
                "Could not reach Telegram. Check the internet connection and try again."
            } else {
                "텔레그램에 연결하지 못했습니다. 인터넷 연결을 확인하고 다시 시도하세요."
            }
            .into(),
            Problem::ApiId => if en {
                "Telegram did not accept the API ID and API hash. Copy both again from my.telegram.org."
            } else {
                "텔레그램이 API ID와 API hash를 받아들이지 않았습니다. my.telegram.org에서 두 값을 다시 복사해 넣으세요."
            }
            .into(),
            Problem::Phone => if en {
                "Telegram did not recognise the phone number. Enter it with the country code, e.g. +821012345678."
            } else {
                "전화번호를 확인하지 못했습니다. 국가 번호를 붙여 입력하세요 (예: +821012345678)."
            }
            .into(),
            Problem::BadCode => if en {
                "The code is not correct. Enter the code Telegram sent again."
            } else {
                "인증 코드가 맞지 않습니다. 텔레그램이 보낸 코드를 다시 입력하세요."
            }
            .into(),
            Problem::CodeExpired => if en {
                "The code expired. Start again to receive a new one."
            } else {
                "인증 코드가 만료되었습니다. 처음부터 다시 시작해 새 코드를 받으세요."
            }
            .into(),
            Problem::BadPassword => if en {
                "The password is not correct."
            } else {
                "2단계 인증 비밀번호가 맞지 않습니다."
            }
            .into(),
            Problem::SignUp => if en {
                "This number has no Telegram account. Sign up in the Telegram app first."
            } else {
                "이 번호로 가입한 텔레그램 계정이 없습니다. 먼저 텔레그램 앱에서 가입하세요."
            }
            .into(),
            Problem::Flood(Some(seconds)) => {
                let minutes = seconds.div_ceil(60).max(1);
                if en {
                    format!("Telegram asked to wait {minutes} min before trying again.")
                } else {
                    format!("요청이 많아 텔레그램이 {minutes}분 뒤에 다시 시도하라고 했습니다.")
                }
            }
            Problem::Flood(None) => if en {
                "Telegram asked to wait before trying again."
            } else {
                "요청이 많아 텔레그램이 잠시 뒤에 다시 시도하라고 했습니다."
            }
            .into(),
            Problem::Expired => if en {
                "The Telegram login ended (signed out on another device). Link the account again."
            } else {
                "텔레그램 로그인이 끝났습니다(다른 기기에서 로그아웃 등). 계정을 다시 연결하세요."
            }
            .into(),
            Problem::Refused(name) => {
                if en {
                    format!("Telegram refused the request ({name}).")
                } else {
                    format!("텔레그램이 요청을 거절했습니다 ({name}).")
                }
            }
        }
    }
}

fn problem(error: &InvocationError) -> Problem {
    match error {
        // The server no longer knows the stored key: the login is gone.
        InvocationError::Transport(grammers_mtproto::transport::Error::BadStatus {
            status: 404,
        }) => Problem::Expired,
        InvocationError::Rpc(rpc) => match rpc.name.as_str() {
            "API_ID_INVALID" | "API_ID_PUBLISHED_FLOOD" => Problem::ApiId,
            "PHONE_NUMBER_INVALID" | "PHONE_NUMBER_BANNED" | "PHONE_NUMBER_FLOOD" => Problem::Phone,
            "PHONE_CODE_EXPIRED" => Problem::CodeExpired,
            "PHONE_CODE_INVALID" | "PHONE_CODE_EMPTY" => Problem::BadCode,
            name if name.starts_with("FLOOD") => Problem::Flood(rpc.value),
            "AUTH_KEY_UNREGISTERED"
            | "SESSION_REVOKED"
            | "SESSION_EXPIRED"
            | "USER_DEACTIVATED" => Problem::Expired,
            _ if rpc.code == 401 => Problem::Expired,
            name => Problem::Refused(name.to_owned()),
        },
        _ => Problem::Network,
    }
}

fn sign_in_problem(error: SignInError) -> Problem {
    match error {
        SignInError::SignUpRequired => Problem::SignUp,
        SignInError::InvalidCode => Problem::BadCode,
        SignInError::InvalidPassword(_) => Problem::BadPassword,
        SignInError::PasswordRequired(_) => Problem::BadPassword,
        SignInError::Other(error) => problem(&error),
    }
}

/// A public channel found in the account.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Found {
    pub handle: String,
    pub title: String,
}

impl Found {
    pub fn source(&self) -> Source {
        Source {
            platform: Platform::Telegram,
            handle: self.handle.clone(),
            title: self.title.clone(),
            ..Source::default()
        }
    }
}

enum Command {
    Code(String),
    Password(String),
}

enum Event {
    CodeSent,
    Retry(Problem),
    PasswordNeeded(Option<String>),
    Syncing,
    /// Linked (or checked again): the account to keep and what it follows.
    Done(Account, Vec<Found>),
    Failed(Problem),
    /// The page stopped waiting for this sign-in.
    Cancelled,
    Expired,
}

/// The account link and its background work.
pub(crate) struct Link {
    path: PathBuf,
    pub account: Option<Account>,
    pub stage: Stage,
    pub problem: Option<Problem>,
    /// Channels added by the last check.
    pub added: Option<usize>,
    commands: Option<UnboundedSender<Command>>,
    attempt: Option<Instant>,
    /// Counts started tasks; events from an abandoned one are ignored.
    generation: u64,
    tx: mpsc::Sender<(u64, Event)>,
    rx: mpsc::Receiver<(u64, Event)>,
}

impl Link {
    pub fn new(root: &Path) -> Self {
        let path = root.join("telegram-account.json");
        let account = std::fs::read(&path)
            .ok()
            .and_then(|bytes| serde_json::from_slice::<Account>(&bytes).ok())
            .filter(|account| account.session().is_some());
        let (tx, rx) = mpsc::channel();
        Self {
            path,
            stage: if account.is_some() {
                Stage::Linked
            } else {
                Stage::Off
            },
            account,
            problem: None,
            added: None,
            commands: None,
            attempt: None,
            generation: 0,
            tx,
            rx,
        }
    }

    pub fn busy(&self) -> bool {
        matches!(
            self.stage,
            Stage::Starting | Stage::Code | Stage::Password(_) | Stage::Syncing
        )
    }

    /// Starts signing in: Telegram sends a code to the account's apps.
    pub fn start(&mut self, ctx: &egui::Context, api_id: i32, api_hash: String, phone: String) {
        if self.busy() {
            return;
        }
        self.problem = None;
        self.added = None;
        if crate::ui_audit::worker_active() {
            self.problem = Some(Problem::Network);
            return;
        }
        let (commands, inbox) = unbounded_channel();
        self.commands = Some(commands);
        self.stage = Stage::Starting;
        self.generation += 1;
        let generation = self.generation;
        let tx = self.tx.clone();
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let notify = |event: Event| {
                let _ = tx.send((generation, event));
                ctx.request_repaint();
            };
            let event = login(api_id, api_hash, phone, inbox, &notify);
            notify(event);
        });
    }

    pub fn code(&mut self, code: &str) {
        self.problem = None;
        if let Some(commands) = &self.commands {
            let _ = commands.send(Command::Code(code.trim().replace([' ', '-'], "")));
        }
    }

    pub fn password(&mut self, password: String) {
        self.problem = None;
        if let Some(commands) = &self.commands {
            let _ = commands.send(Command::Password(password));
        }
    }

    /// Abandons a sign-in that is waiting for a code or password.
    pub fn cancel(&mut self) {
        if matches!(
            self.stage,
            Stage::Starting | Stage::Code | Stage::Password(_)
        ) {
            self.generation += 1;
        }
        self.commands = None;
        self.problem = None;
        if !matches!(self.stage, Stage::Linked | Stage::Syncing) {
            self.stage = if self.account.is_some() {
                Stage::Linked
            } else {
                Stage::Off
            };
        }
    }

    /// Reads the followed channels of the linked account again.
    pub fn sync(&mut self, ctx: &egui::Context) {
        let Some(account) = self.account.clone() else {
            return;
        };
        if self.busy() {
            return;
        }
        self.attempt = Some(Instant::now());
        self.problem = None;
        if crate::ui_audit::worker_active() {
            self.problem = Some(Problem::Network);
            return;
        }
        self.stage = Stage::Syncing;
        self.generation += 1;
        let generation = self.generation;
        let tx = self.tx.clone();
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let _ = tx.send((generation, check(account)));
            ctx.request_repaint();
        });
    }

    /// Whether the linked account is due for its regular check.
    pub fn due(&self) -> bool {
        let Some(account) = &self.account else {
            return false;
        };
        if self.busy() || self.attempt.is_some_and(|time| time.elapsed() < RETRY) {
            return false;
        }
        account
            .synced
            .and_then(|time| (Utc::now() - time).to_std().ok())
            .is_none_or(|age| age >= SYNC)
    }

    /// Forgets the account here and signs this login out at Telegram in the background.
    pub fn unlink(&mut self) {
        self.generation += 1;
        self.commands = None;
        self.problem = None;
        self.added = None;
        self.stage = Stage::Off;
        if let Err(error) = std::fs::remove_file(&self.path) {
            if error.kind() != std::io::ErrorKind::NotFound {
                tracing::warn!("Telegram account file: {error}");
            }
        }
        if let Some(account) = self.account.take() {
            if !crate::ui_audit::worker_active() {
                std::thread::spawn(move || sign_out(account));
            }
        }
    }

    /// Applies finished work. Returns the channels found by a sign-in or check.
    pub fn poll(&mut self) -> Option<Vec<Found>> {
        let mut found = None;
        while let Ok((generation, event)) = self.rx.try_recv() {
            if generation != self.generation {
                continue;
            }
            match event {
                Event::CodeSent => self.stage = Stage::Code,
                Event::Retry(problem) => self.problem = Some(problem),
                Event::PasswordNeeded(hint) => self.stage = Stage::Password(hint),
                Event::Syncing => {
                    self.commands = None;
                    self.stage = Stage::Syncing;
                }
                Event::Done(account, channels) => {
                    self.commands = None;
                    self.stage = Stage::Linked;
                    if let Err(error) = store(&self.path, &account) {
                        tracing::warn!("Telegram account file: {error}");
                    }
                    self.account = Some(account);
                    found = Some(channels);
                }
                Event::Failed(problem) => {
                    self.commands = None;
                    self.stage = if self.account.is_some() {
                        Stage::Linked
                    } else {
                        Stage::Off
                    };
                    self.problem = Some(problem);
                }
                Event::Cancelled => {}
                Event::Expired => {
                    self.unlink();
                    self.problem = Some(Problem::Expired);
                }
            }
        }
        found
    }

    /// A fixed account for the UI audit, which never signs in.
    #[cfg(feature = "ui-audit")]
    pub fn install(&mut self, linked: bool) {
        self.commands = None;
        self.problem = None;
        self.added = None;
        if linked {
            self.account = Some(Account {
                name: "검토용 계정".into(),
                synced: Some(Utc::now() - chrono::Duration::minutes(12)),
                channels: 14,
                private: 3,
                ..Account::default()
            });
            self.stage = Stage::Linked;
        } else {
            self.account = None;
            self.stage = Stage::Off;
        }
    }
}

/// Writes the account file, readable only by this user where the system allows.
/// Writes the account file whole or not at all. Errors carry no path, so they can be logged.
fn store(path: &Path, account: &Account) -> std::io::Result<()> {
    let folder = path.parent().unwrap_or(Path::new("."));
    let unnamed = |error: std::io::Error| std::io::Error::from(error.kind());
    std::fs::create_dir_all(folder).map_err(unnamed)?;
    let mut file = tempfile::NamedTempFile::new_in(folder).map_err(unnamed)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;
        file.as_file()
            .set_permissions(std::fs::Permissions::from_mode(0o600))
            .map_err(unnamed)?;
    }
    serde_json::to_writer(&mut file, account).map_err(std::io::Error::from)?;
    file.persist(path).map_err(|error| unnamed(error.error))?;
    Ok(())
}

fn runtime() -> Option<tokio::runtime::Runtime> {
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .ok()
}

async fn answer<T, E>(
    future: impl std::future::Future<Output = Result<T, E>>,
    map: impl FnOnce(E) -> Problem,
) -> Result<T, Problem> {
    match tokio::time::timeout(ANSWER, future).await {
        Ok(result) => result.map_err(map),
        Err(_) => Err(Problem::Network),
    }
}

/// Public channels the account follows, and how many have no public address.
async fn channels(client: &Client) -> Result<(Vec<Found>, usize), Problem> {
    let mut dialogs = client.iter_dialogs();
    let mut found = Vec::new();
    let mut private = 0;
    while let Some(dialog) = answer(dialogs.next(), |error| problem(&error)).await? {
        let Peer::Channel(channel) = dialog.peer() else {
            continue;
        };
        let handle = channel
            .username()
            .or_else(|| channel.usernames().into_iter().next())
            .and_then(|name| crate::feeds::normalize(Platform::Telegram, name));
        match handle {
            Some(handle) if !found.iter().any(|f: &Found| f.handle == handle) => {
                found.push(Found {
                    handle,
                    title: channel.title().to_owned(),
                })
            }
            Some(_) => {}
            None => private += 1,
        }
    }
    Ok((found, private))
}

fn connect(session: Arc<MemorySession>, api_id: i32) -> (Client, tokio::task::JoinHandle<()>) {
    let pool = SenderPool::new(session, api_id);
    let client = Client::new(pool.handle);
    let runner = tokio::spawn(pool.runner.run());
    (client, runner)
}

async fn finish(client: Client, runner: tokio::task::JoinHandle<()>) {
    client.disconnect();
    let _ = tokio::time::timeout(Duration::from_secs(5), runner).await;
}

/// Signs in step by step, reporting each step through `notify`, then reads the channels.
fn login(
    api_id: i32,
    api_hash: String,
    phone: String,
    mut inbox: UnboundedReceiver<Command>,
    notify: &dyn Fn(Event),
) -> Event {
    let Some(runtime) = runtime() else {
        return Event::Failed(Problem::Network);
    };
    runtime.block_on(async {
        let session = Arc::new(MemorySession::default());
        let (client, runner) = connect(Arc::clone(&session), api_id);
        let result = async {
            let token = answer(
                client.request_login_code(phone.trim(), api_hash.trim()),
                |e| problem(&e),
            )
            .await?;
            notify(Event::CodeSent);
            let mut password = None;
            let user = loop {
                let command = tokio::time::timeout(TYPING, inbox.recv()).await;
                let Ok(Some(command)) = command else {
                    // Cancelled from the page or left waiting too long.
                    return Err(None);
                };
                match (command, password.take()) {
                    (Command::Code(code), None) => {
                        match tokio::time::timeout(ANSWER, client.sign_in(&token, &code)).await {
                            Err(_) => return Err(Some(Problem::Network)),
                            Ok(Ok(user)) => break user,
                            Ok(Err(SignInError::PasswordRequired(next))) => {
                                notify(Event::PasswordNeeded(next.hint().map(str::to_owned)));
                                password = Some(next);
                            }
                            Ok(Err(SignInError::InvalidCode)) => {
                                notify(Event::Retry(Problem::BadCode))
                            }
                            Ok(Err(error)) => return Err(Some(sign_in_problem(error))),
                        }
                    }
                    (Command::Password(secret), Some(next)) => {
                        match tokio::time::timeout(ANSWER, client.check_password(next, secret))
                            .await
                        {
                            Err(_) => return Err(Some(Problem::Network)),
                            Ok(Ok(user)) => break user,
                            Ok(Err(SignInError::InvalidPassword(again))) => {
                                notify(Event::Retry(Problem::BadPassword));
                                password = Some(again);
                            }
                            Ok(Err(error)) => return Err(Some(sign_in_problem(error))),
                        }
                    }
                    (_, waiting) => password = waiting,
                }
            };
            notify(Event::Syncing);
            let name = user.full_name();
            let (found, private) = channels(&client).await.map_err(Some)?;
            let mut account = Account::from_session(&session, api_id, name);
            account.synced = Some(Utc::now());
            account.channels = found.len();
            account.private = private;
            Ok((account, found))
        }
        .await;
        finish(client, runner).await;
        match result {
            Ok((account, found)) => Event::Done(account, found),
            Err(Some(problem)) => Event::Failed(problem),
            Err(None) => Event::Cancelled,
        }
    })
}

/// Reads the followed channels with the stored login.
fn check(mut account: Account) -> Event {
    let Some(session) = account.session() else {
        return Event::Expired;
    };
    let Some(runtime) = runtime() else {
        return Event::Failed(Problem::Network);
    };
    runtime.block_on(async {
        let session = Arc::new(session);
        let (client, runner) = connect(Arc::clone(&session), account.api_id);
        let result = async {
            if !answer(client.is_authorized(), |e| problem(&e)).await? {
                return Err(Problem::Expired);
            }
            channels(&client).await
        }
        .await;
        finish(client, runner).await;
        match result {
            Ok((found, private)) => {
                let refreshed = Account::from_session(&session, account.api_id, String::new());
                if !refreshed.dcs.is_empty() {
                    account.home_dc = refreshed.home_dc;
                    account.dcs = refreshed.dcs;
                }
                account.synced = Some(Utc::now());
                account.channels = found.len();
                account.private = private;
                Event::Done(account, found)
            }
            Err(Problem::Expired) => Event::Expired,
            Err(problem) => Event::Failed(problem),
        }
    })
}

fn sign_out(account: Account) {
    let (Some(runtime), Some(session)) = (runtime(), account.session()) else {
        return;
    };
    runtime.block_on(async {
        let (client, runner) = connect(Arc::new(session), account.api_id);
        let _ = tokio::time::timeout(Duration::from_secs(15), client.sign_out()).await;
        finish(client, runner).await;
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stored_session_round_trips_without_secrets_of_the_form() {
        let mut data = SessionData {
            home_dc: 4,
            ..SessionData::default()
        };
        let mut key = [0_u8; 256];
        key.iter_mut()
            .enumerate()
            .for_each(|(index, byte)| *byte = index as u8);
        data.dc_options.get_mut(&4).expect("dc 4").auth_key = Some(key);
        let session = MemorySession::from(data);
        let account = Account::from_session(&session, 12345, "검토용".into());
        assert_eq!(account.home_dc, 4);
        assert_eq!(account.dcs.len(), 1);
        let text = serde_json::to_string(&account).expect("serialize");
        assert!(!text.contains("hash") && !text.contains("phone"));
        let back: Account = serde_json::from_str(&text).expect("read back");
        let restored = back.session().expect("usable session");
        assert_eq!(restored.home_dc_id().expect("home"), 4);
        let option = restored.dc_option(4).expect("read").expect("dc 4");
        assert_eq!(option.auth_key, Some(key));
        // A file without a key for the home datacenter is not a login.
        let broken = Account {
            dcs: Vec::new(),
            ..back
        };
        assert!(broken.session().is_none());
    }

    #[test]
    fn problems_read_as_user_messages() {
        let rpc = |code: i32, name: &str, value: Option<u32>| {
            InvocationError::Rpc(grammers_client::sender::RpcError {
                code,
                name: name.into(),
                value,
                caused_by: None,
            })
        };
        assert_eq!(problem(&rpc(400, "API_ID_INVALID", None)), Problem::ApiId);
        assert_eq!(
            problem(&rpc(420, "FLOOD_WAIT", Some(90))),
            Problem::Flood(Some(90))
        );
        assert_eq!(
            problem(&rpc(401, "AUTH_KEY_UNREGISTERED", None)),
            Problem::Expired
        );
        assert!(Problem::Flood(Some(90)).message(false).contains("2분"));
        assert!(Problem::Phone.message(false).contains("+82"));
    }

    /// Run by hand: `cargo test feeds_link -- --ignored`. No account or phone is used;
    /// a dummy app ID only shows that a key exchange and one answer come back.
    #[test]
    #[ignore = "network: connects to Telegram"]
    fn telegram_answers_a_client_that_is_not_signed_in() {
        let runtime = runtime().expect("runtime");
        let outcome = runtime.block_on(async {
            let (client, runner) = connect(Arc::new(MemorySession::default()), 1);
            let result = answer(client.is_authorized(), |error| problem(&error)).await;
            finish(client, runner).await;
            result
        });
        assert!(
            matches!(
                outcome,
                Ok(false) | Err(Problem::ApiId) | Err(Problem::Expired)
            ),
            "{outcome:?}"
        );
    }

    #[test]
    fn a_new_link_with_no_file_is_off_and_not_due() {
        let folder = tempfile::tempdir().expect("folder");
        let link = Link::new(folder.path());
        assert_eq!(link.stage, Stage::Off);
        assert!(!link.due());
        std::fs::write(folder.path().join("telegram-account.json"), b"{broken").expect("write");
        assert!(Link::new(folder.path()).account.is_none());
    }
}
