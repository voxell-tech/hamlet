//! The chief's account at the bazaar: made with an email, a password
//! and a username, and the 6-digit code sent to the email; signed in
//! and out; a forgotten password chosen again; the username and the
//! password changed; who they are, what they own and sell; and what
//! a seller needs, the seller terms agreed to and payouts set up on
//! Stripe. A server that is restarting is asked again for a while.

use std::future::Future;

use bevy::app::{App, Update};
use bevy::ecs::resource::Resource;
use bevy::ecs::schedule::IntoScheduleConfigs;
use bevy::ecs::system::Res;
use bevy::ecs::world::World;

use crate::bazaar::market::check::is_checked;
use crate::bazaar::market::client::{self, Refusal};
use crate::bazaar::market::lot::{
    Me, Owned, Payouts, Signed, Sold, Terms, User,
};
use crate::bazaar::market::{
    self, Market, ask_shelves, call, session, vault,
};
use crate::bazaar::shelf::now;

/// The time between asks of a server that is not answering, in
/// milliseconds.
const RETRY_EVERY: u64 = 5_000;

/// The longest a server that is not answering is asked again.
const RETRY_FOR: u64 = 2 * 60 * 1000;

/// The fewest characters of a password.
const PASSWORD: usize = 10;

/// The digits of the code sent to an email.
const CODE: usize = 6;

pub(super) fn plugin(app: &mut App) {
    app.init_resource::<Entry>()
        .init_resource::<Retry>()
        .add_systems(
            Update,
            poll.run_if(|retry: Res<Retry>| retry.0.is_some()),
        );
}

/// The chief at the bazaar.
#[derive(Clone, Debug, PartialEq, Default)]
pub(crate) enum Account {
    #[default]
    Out,
    In(User),
}

/// A sheet of the account, open in place of the stall's page.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Sheet {
    SignIn,
    SignUp,
    /// The code sent to the email, to verify it.
    Code,
    Forgot,
    /// The code sent for a forgotten password, and the new one.
    Reset,
    /// Who is signed in, and what a seller needs.
    Account,
    /// A username to choose or change.
    Rename,
    Password,
    /// The seller terms, to read and agree to.
    Terms,
}

impl Sheet {
    pub fn title(self) -> &'static str {
        match self {
            Sheet::SignIn => "Sign in",
            Sheet::SignUp => "Make an account",
            Sheet::Code => "Verify your email",
            Sheet::Forgot => "Forgot your password",
            Sheet::Reset => "Choose a new password",
            Sheet::Account => "Your account",
            Sheet::Rename => "Choose a username",
            Sheet::Password => "Change your password",
            Sheet::Terms => "Seller terms",
        }
    }

    /// Only the one signed in has it.
    pub fn is_private(self) -> bool {
        matches!(
            self,
            Sheet::Account
                | Sheet::Rename
                | Sheet::Password
                | Sheet::Terms
        )
    }
}

/// A field of a sheet.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Slot {
    Email,
    Username,
    /// The password to sign in or sign up with, or the one to
    /// change.
    Password,
    /// The password typed again.
    Again,
    Code,
    /// The new password, to reset or change it to.
    Fresh,
}

/// What the chief wrote on the sheets of the account, which sheet is
/// open and how asking goes.
#[derive(Resource, Default)]
pub(crate) struct Entry {
    pub sheet: Option<Sheet>,
    pub email: String,
    pub username: String,
    pub password: String,
    pub again: String,
    pub code: String,
    pub fresh: String,
    /// A call is out for what was written.
    pub asking: bool,
    /// Why the last try did not go through.
    pub problem: Option<String>,
    /// What came of the last try, where it went on to a sheet.
    pub said: Option<String>,
}

impl Entry {
    pub fn slot(&mut self, slot: Slot) -> &mut String {
        match slot {
            Slot::Email => &mut self.email,
            Slot::Username => &mut self.username,
            Slot::Password => &mut self.password,
            Slot::Again => &mut self.again,
            Slot::Code => &mut self.code,
            Slot::Fresh => &mut self.fresh,
        }
    }

    pub fn text(&self, slot: Slot) -> &str {
        match slot {
            Slot::Email => &self.email,
            Slot::Username => &self.username,
            Slot::Password => &self.password,
            Slot::Again => &self.again,
            Slot::Code => &self.code,
            Slot::Fresh => &self.fresh,
        }
    }

    /// Opens `sheet`, keeping the email and the username written but
    /// no secret, and whatever was said. The password of a sign-up
    /// or a sign-in is kept for the code's sheet, as the account's
    /// vault is opened with it once the email is verified.
    fn open(&mut self, sheet: Sheet) {
        self.sheet = Some(sheet);
        self.asking = false;
        self.problem = None;
        self.said = None;
        if sheet != Sheet::Code {
            self.password.clear();
        }
        for secret in
            [&mut self.again, &mut self.code, &mut self.fresh]
        {
            secret.clear();
        }
    }

    /// Goes on to `sheet`, saying `words` there.
    fn turn(&mut self, sheet: Sheet, words: Option<String>) {
        self.open(sheet);
        self.said = words;
    }

    /// Says why the last try went wrong.
    fn fail(&mut self, why: impl Into<String>) {
        self.asking = false;
        self.said = None;
        self.problem = Some(why.into());
    }

    /// A call is out and its sheet is still open.
    fn is_waiting(&self) -> bool {
        self.asking && self.sheet.is_some()
    }

    /// Why `which` cannot be asked with what is written.
    fn check(&self, which: Call) -> Result<(), &'static str> {
        match which {
            Call::SignUp => {
                has_email(&self.email)?;
                fits_username(&self.username)?;
                new_password(&self.password, &self.again)
            }
            Call::Verify => {
                has_email(&self.email)?;
                has_code(&self.code)
            }
            Call::Resend | Call::Forgot => has_email(&self.email),
            Call::SignIn => {
                has_email(&self.email)?;
                has_password(&self.password)
            }
            Call::Reset => {
                has_email(&self.email)?;
                has_code(&self.code)?;
                new_password(&self.fresh, &self.again)
            }
            Call::Rename => fits_username(&self.username),
            Call::Password => {
                has_password(&self.password)?;
                new_password(&self.fresh, &self.again)
            }
        }
    }
}

fn has_email(email: &str) -> Result<(), &'static str> {
    match email.trim().contains('@') {
        true => Ok(()),
        false => Err("Type your email."),
    }
}

fn has_password(password: &str) -> Result<(), &'static str> {
    match password.is_empty() {
        true => Err("Type your password."),
        false => Ok(()),
    }
}

fn has_code(code: &str) -> Result<(), &'static str> {
    let code = code.trim();
    match code.len() == CODE
        && code.bytes().all(|byte| byte.is_ascii_digit())
    {
        true => Ok(()),
        false => Err("Type the 6 digits of the code."),
    }
}

/// `name` is a username the bazaar takes.
fn fits_username(name: &str) -> Result<(), &'static str> {
    let name = name.trim();
    let fits = (3..=24).contains(&name.len())
        && name.bytes().all(|b| {
            b.is_ascii_lowercase()
                || b.is_ascii_digit()
                || b == b'-'
                || b == b'_'
        });
    match fits {
        true => Ok(()),
        false => {
            Err("Use 3 to 24 lowercase letters, digits, - or _.")
        }
    }
}

/// `password` is long enough, and typed the same `again`.
fn new_password(
    password: &str,
    again: &str,
) -> Result<(), &'static str> {
    if password.chars().count() < PASSWORD {
        return Err("Make the password at least 10 characters.");
    }
    match password == again {
        true => Ok(()),
        false => Err("The two passwords are not the same."),
    }
}

/// What the sheets ask of the bazaar.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Call {
    SignUp,
    Verify,
    Resend,
    SignIn,
    Forgot,
    Reset,
    Rename,
    Password,
}

/// Where a sheet goes on what the bazaar answered.
#[derive(Debug, PartialEq)]
enum Step {
    /// On to `sheet`, saying the words there.
    Turn(Sheet, String),
    /// The password is chosen: sign in with it.
    SignIn,
    /// Nothing more to do.
    Done,
    /// Stay, saying why it did not go through.
    Stay(String),
}

/// Where the sheet goes when `which`, asked for `email`, was
/// answered by `answer`.
fn step(
    which: Call,
    email: &str,
    answer: Result<(), Refusal>,
) -> Step {
    match (which, answer) {
        (Call::SignUp, Ok(())) => Step::Turn(
            Sheet::Code,
            format!(
                "If {email} can have an account, we sent a code to \
                 it. Type it to verify the email."
            ),
        ),
        (Call::Resend, Ok(())) => Step::Turn(
            Sheet::Code,
            format!("We sent a new code to {email}."),
        ),
        (Call::Forgot, Ok(())) => Step::Turn(
            Sheet::Reset,
            format!(
                "If {email} has an account, we sent a code to it."
            ),
        ),
        (Call::Reset, Ok(())) => Step::SignIn,
        (_, Ok(())) => Step::Done,
        (_, Err(why)) => Step::Stay(why.words()),
    }
}

/// Where the sheet goes when signing in for `email` was refused: to
/// the code, where the email is not verified, as the bazaar sends a
/// new one then.
fn after_refused(email: &str, why: &Refusal) -> Step {
    match why.code.as_str() {
        "EMAIL_NOT_VERIFIED" => Step::Turn(
            Sheet::Code,
            format!(
                "Your email is not verified yet. We sent a code to \
                 {email}."
            ),
        ),
        _ => Step::Stay(why.words()),
    }
}

/// Asking the server after something again and again, until it says
/// or the time runs out, in milliseconds since 1970.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Asking {
    pub next: u64,
    pub every: u64,
    pub until: u64,
    /// An ask is on its way.
    pub out: bool,
}

impl Asking {
    pub fn new(now: u64, every: u64, lasting: u64) -> Asking {
        Asking {
            next: now + every,
            every,
            until: now + lasting,
            out: false,
        }
    }

    /// True when the next ask is due at `now`.
    pub fn due(&self, now: u64) -> bool {
        !self.out && now >= self.next
    }

    /// The answer came at `now`; the next ask is due in a while.
    pub fn heard(&mut self, now: u64) {
        self.out = false;
        self.next = now + self.every;
    }

    pub fn over(&self, now: u64) -> bool {
        now > self.until
    }
}

/// What is asked again while the server does not answer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Again {
    SignIn,
    Account,
}

/// What is asked again, how, and what the last answer was.
#[derive(Resource, Default)]
struct Retry(Option<(Again, Asking, String)>);

/// What the server answered about the account.
#[derive(Debug)]
pub(crate) enum Answer {
    SignIn(Result<Signed, Refusal>),
    Verify(Result<Signed, Refusal>),
    /// A call that answers with nothing but that it went through.
    Sent(Call, Result<(), Refusal>),
    /// The username asked for.
    Rename(String, Result<(), Refusal>),
    /// The new token, where the password change made one.
    Password(Result<Option<String>, Refusal>),
    SignOut,
    Me(Result<Me, Refusal>),
    Library(Result<Vec<Owned>, Refusal>),
    Mine(Result<Vec<Sold>, Refusal>),
    Terms(Result<Terms, Refusal>),
    /// The version of the seller terms agreed to.
    Agreed(String, Result<(), Refusal>),
    Paid(Result<Payouts, Refusal>),
    /// The address of Stripe's page to set up payouts on.
    Link(Result<String, Refusal>),
}

/// Asks the bazaar, as `ask`, and takes in what it came to as the
/// account's `answer`.
fn dispatch<T: Send + 'static>(
    world: &mut World,
    ask: impl Future<Output = Result<T, Refusal>> + Send + 'static,
    answer: impl FnOnce(Result<T, Refusal>) -> Answer + Send + 'static,
) {
    call(world, ask, move |came| {
        market::Answer::Account(answer(came))
    });
}

/// Opens `url` in the browser, if it is a web address.
pub(crate) fn browse(_world: &mut World, url: &str) {
    if url.starts_with("https://") || url.starts_with("http://") {
        hamlet_desktop::open::browse(url);
    }
}

/// Opens the sheet the chief signs in from.
pub(crate) fn enter(world: &mut World) {
    if !world.resource::<Market>().signed_in() {
        world.resource_mut::<Entry>().open(Sheet::SignIn);
    }
}

/// Opens `sheet`; one that is the signed in one's alone opens the
/// sheet of signing in when nobody is.
pub(crate) fn go(world: &mut World, sheet: Sheet) {
    let signed = world.resource::<Market>().signed_in();
    let sheet = match signed || !sheet.is_private() {
        true => sheet,
        false => Sheet::SignIn,
    };
    world.resource_mut::<Entry>().open(sheet);
    if signed && sheet == Sheet::Terms {
        ask_terms(world);
    }
}

/// Opens the sheet of the chief's account, who they are and what a
/// seller needs.
pub(crate) fn open_account(world: &mut World) {
    go(world, Sheet::Account);
    ask_account(world);
}

/// Shuts the sheet open and forgets what was written on it.
pub(crate) fn cancel(world: &mut World) {
    world.resource_mut::<Market>().paying = false;
    wipe(world);
}

/// Forgets what was written, and what is asked again.
fn wipe(world: &mut World) {
    *world.resource_mut::<Entry>() = Entry::default();
    world.resource_mut::<Retry>().0 = None;
}

/// Shuts the sheet open once what it was for is done, and says what
/// came of it where the stall says things.
fn finish(world: &mut World, words: impl Into<String>) {
    wipe(world);
    world.resource_mut::<Market>().say(words, false);
}

/// Asks the call `which` of what was written, or says why it cannot
/// be asked.
fn ask(world: &mut World, which: Call) {
    let token = world.resource::<Market>().token();
    let mut entry = world.resource_mut::<Entry>();
    if let Err(why) = entry.check(which) {
        return entry.fail(why);
    }
    let signed = matches!(which, Call::Rename | Call::Password);
    if signed && token.is_none() {
        return entry.fail("Sign in to your account first.");
    }
    entry.asking = true;
    entry.problem = None;
    entry.said = None;
    let email = entry.email.trim().to_string();
    let username = entry.username.trim().to_string();
    let code = entry.code.trim().to_string();
    let (password, fresh) =
        (entry.password.clone(), entry.fresh.clone());
    let token = token.unwrap_or_default();
    let sent = move |came| Answer::Sent(which, came);
    match which {
        Call::SignUp => dispatch(
            world,
            async move {
                client::sign_up(&email, &password, &username)
                    .await
                    .map(drop)
            },
            sent,
        ),
        Call::Verify => dispatch(
            world,
            async move { client::verify(&email, &code).await },
            Answer::Verify,
        ),
        Call::Resend => dispatch(
            world,
            async move { client::resend(&email).await },
            sent,
        ),
        Call::SignIn => {
            world.resource_mut::<Retry>().0 = None;
            ask_sign_in(world, email, password);
        }
        Call::Forgot => dispatch(
            world,
            async move { client::forgot(&email).await },
            sent,
        ),
        Call::Reset => dispatch(
            world,
            async move { client::reset(&email, &code, &fresh).await },
            sent,
        ),
        Call::Rename => {
            let named = username.clone();
            dispatch(
                world,
                async move { client::rename(&token, &username).await },
                move |came| Answer::Rename(named, came),
            );
        }
        Call::Password => dispatch(
            world,
            async move {
                client::change_password(&token, &password, &fresh)
                    .await
            },
            Answer::Password,
        ),
    }
}

fn ask_sign_in(world: &mut World, email: String, password: String) {
    dispatch(
        world,
        async move { client::sign_in(&email, &password).await },
        Answer::SignIn,
    );
}

/// Makes an account of the email, the username and the password
/// written.
pub(crate) fn sign_up(world: &mut World) {
    ask(world, Call::SignUp);
}

/// Verifies the email with the code written.
pub(crate) fn verify(world: &mut World) {
    ask(world, Call::Verify);
}

/// Asks for another code to verify the email with.
pub(crate) fn resend(world: &mut World) {
    ask(world, Call::Resend);
}

/// Signs in with what was written on the sheet.
pub(crate) fn sign_in(world: &mut World) {
    ask(world, Call::SignIn);
}

/// Asks for a code to choose a new password with.
pub(crate) fn forgot(world: &mut World) {
    ask(world, Call::Forgot);
}

/// Chooses the new password written, with the code.
pub(crate) fn reset(world: &mut World) {
    ask(world, Call::Reset);
}

/// Chooses the username written.
pub(crate) fn choose_username(world: &mut World) {
    ask(world, Call::Rename);
}

/// Changes the password from the one written to the new one.
pub(crate) fn change_password(world: &mut World) {
    ask(world, Call::Password);
}

/// Signs out of the bazaar.
pub(crate) fn sign_out(world: &mut World) {
    if let Some(token) = world.resource::<Market>().token() {
        // The server forgets the token too; nothing waits for it.
        dispatch(
            world,
            async move { client::sign_out(&token).await },
            |_| Answer::SignOut,
        );
    }
    forget(world);
}

/// Forgets the one signed in, here and for the next run.
fn forget(world: &mut World) {
    let mut market = world.resource_mut::<Market>();
    market.token = None;
    market.account = Account::Out;
    market.me = None;
    market.paying = false;
    market.library.clear();
    market.mine.clear();
    for detail in market.details.values_mut() {
        detail.owned = false;
    }
    vault::forget(world);
    wipe(world);
    session::keep(world, None);
}

/// Asks the seller terms in force.
fn ask_terms(world: &mut World) {
    dispatch(world, client::seller_terms(), Answer::Terms);
}

/// Opens the seller terms, to read and agree to.
pub(crate) fn read_terms(world: &mut World) {
    world.resource_mut::<Market>().paying = false;
    go(world, Sheet::Terms);
}

/// Agrees to the seller terms shown.
pub(crate) fn agree(world: &mut World) {
    let market = world.resource::<Market>();
    let (Some(token), Some(terms)) =
        (market.token(), market.terms.clone())
    else {
        return;
    };
    let mut entry = world.resource_mut::<Entry>();
    entry.asking = true;
    entry.problem = None;
    let version = terms.version;
    let sent = version.clone();
    dispatch(
        world,
        async move { client::agree(&token, &sent).await },
        move |came| Answer::Agreed(version, came),
    );
}

/// Asks what the one signed in sells.
pub(crate) fn ask_mine(world: &mut World) {
    let Some(token) = world.resource::<Market>().token() else {
        return;
    };
    dispatch(
        world,
        async move { client::mine(&token).await },
        Answer::Mine,
    );
}

/// Asks Stripe, through the bazaar, whether the chief can be paid.
pub(crate) fn check_payouts(world: &mut World) {
    let Some(token) = world.resource::<Market>().token() else {
        return enter(world);
    };
    world
        .resource_mut::<Market>()
        .say("Asking Stripe...", false);
    dispatch(
        world,
        async move { client::payouts_state(&token).await },
        Answer::Paid,
    );
}

/// Opens Stripe's page where the chief sets up how they are paid,
/// once they have agreed to the seller terms, which are shown first
/// where they have not.
pub(crate) fn set_up_payouts(world: &mut World) {
    let agreed = world
        .resource::<Market>()
        .me
        .as_ref()
        .map(|me| me.has_terms);
    match agreed {
        Some(true) => ask_link(world),
        Some(false) => {
            world.resource_mut::<Market>().paying = true;
            go(world, Sheet::Terms);
        }
        None => {
            enter(world);
            ask_account(world);
        }
    }
}

fn ask_link(world: &mut World) {
    let Some(token) = world.resource::<Market>().token() else {
        return enter(world);
    };
    world.resource_mut::<Market>().say(
        "Asking Stripe for the page to set up payouts...",
        false,
    );
    dispatch(
        world,
        async move { client::payouts_link(&token).await },
        Answer::Link,
    );
}

/// Asks who is signed in, what they own and what they sell, and the
/// seller terms in force.
pub(crate) fn ask_account(world: &mut World) {
    let Some(token) = world.resource::<Market>().token() else {
        return;
    };
    let kept = token.clone();
    dispatch(
        world,
        async move { client::me(&kept).await },
        Answer::Me,
    );
    let kept = token.clone();
    dispatch(
        world,
        async move { client::library(&kept).await },
        Answer::Library,
    );
    dispatch(
        world,
        async move { client::mine(&token).await },
        Answer::Mine,
    );
    ask_terms(world);
}

/// Asks the server again, when that is due.
fn poll(world: &mut World) {
    let now = now();
    let Some((again, asking, words)) =
        world.resource::<Retry>().0.clone()
    else {
        return;
    };
    let signed = world.resource::<Market>().signed_in();
    if asking.over(now) || (again == Again::Account && !signed) {
        world.resource_mut::<Retry>().0 = None;
        match again {
            Again::SignIn => {
                world.resource_mut::<Entry>().fail(words);
            }
            Again::Account if signed => {
                world.resource_mut::<Market>().say(words, true);
            }
            Again::Account => {}
        }
        return;
    }
    if !asking.due(now) {
        return;
    }
    if let Some((_, asking, _)) = &mut world.resource_mut::<Retry>().0
    {
        asking.out = true;
    }
    match again {
        Again::SignIn => {
            let entry = world.resource::<Entry>();
            let (email, password) = (
                entry.email.trim().to_string(),
                entry.password.clone(),
            );
            ask_sign_in(world, email, password);
        }
        Again::Account => ask_account(world),
    }
}

/// Asks `again` once more in a while, `words` being why it must be.
fn retry(world: &mut World, again: Again, words: String) {
    let now = now();
    let mut retry = world.resource_mut::<Retry>();
    match &mut retry.0 {
        Some((was, asking, last)) if *was == again => {
            asking.heard(now);
            *last = words;
        }
        slot => {
            *slot = Some((
                again,
                Asking::new(now, RETRY_EVERY, RETRY_FOR),
                words,
            ));
        }
    }
}

/// Stops asking again `again`, which was answered.
fn settled(world: &mut World, again: Again) {
    let mut retry = world.resource_mut::<Retry>();
    if retry.0.as_ref().is_some_and(|(was, ..)| *was == again) {
        retry.0 = None;
    }
}

pub(super) fn answered(world: &mut World, answer: Answer) {
    match answer {
        Answer::SignIn(Ok(signed)) | Answer::Verify(Ok(signed)) => {
            signed_in(world, signed);
        }
        Answer::SignIn(Err(why)) => signing_failed(world, &why),
        Answer::Verify(Err(why)) => refused(world, &why),
        Answer::Sent(which, came) => sent(world, which, came),
        Answer::Rename(name, came) => renamed(world, &name, came),
        Answer::Password(came) => password_changed(world, came),
        Answer::SignOut => {}
        Answer::Me(Ok(me)) => {
            settled(world, Again::Account);
            let mut market = world.resource_mut::<Market>();
            if market.signed_in() {
                market.account = Account::In(me.user.clone());
                market.me = Some(me);
                market.settle_terms();
            }
        }
        Answer::Library(Ok(owned)) => {
            let mut market = world.resource_mut::<Market>();
            if market.signed_in() {
                market.library = owned;
            }
        }
        Answer::Mine(Ok(sold)) => {
            let mut market = world.resource_mut::<Market>();
            if !market.signed_in() {
                return;
            }
            // What passed its checks is live now.
            let passed =
                market.mine.iter().filter(|was| is_checked(was)).any(
                    |was| {
                        sold.iter().any(|now| {
                            now.listing.id == was.listing.id
                                && !is_checked(now)
                        })
                    },
                );
            market.mine = sold;
            if passed {
                ask_shelves(world);
            }
        }
        Answer::Terms(Ok(terms)) => {
            let mut market = world.resource_mut::<Market>();
            market.terms = Some(terms);
            market.settle_terms();
        }
        Answer::Terms(Err(why)) => {
            // Terms read before stay on the sheet.
            let shown = world.resource::<Market>().terms.is_some();
            let entry = world.resource::<Entry>();
            if !shown && entry.sheet == Some(Sheet::Terms) {
                world.resource_mut::<Entry>().fail(why.words());
            }
        }
        Answer::Agreed(version, came) => agreed(world, version, came),
        Answer::Paid(Ok(payouts)) => {
            let mut market = world.resource_mut::<Market>();
            if let Some(me) = &mut market.me {
                me.payouts = payouts;
                market.say(payout_words(payouts), false);
            }
        }
        Answer::Link(Ok(url)) => {
            browse(world, &url);
            world.resource_mut::<Market>().say(
                "Stripe opened in your browser. Come back once you \
                 have finished there, and choose Check again.",
                false,
            );
        }
        Answer::Me(Err(why))
        | Answer::Library(Err(why))
        | Answer::Mine(Err(why)) => failed(world, &why),
        Answer::Paid(Err(why)) | Answer::Link(Err(why)) => {
            if why.signed_out() {
                return failed(world, &why);
            }
            world.resource_mut::<Market>().say(why.words(), true);
        }
    }
}

/// What Stripe's answer about payouts comes to, in a few words.
pub(crate) fn payout_words(payouts: Payouts) -> &'static str {
    match (payouts.can_charge(), payouts.connected) {
        (true, _) => {
            "Payouts are set up: you can put up listings for a price."
        }
        (false, true) => {
            "Stripe has your details but is not ready to pay you \
             yet. Finish setting up payouts, then check again."
        }
        (false, false) => "Payouts are not set up yet.",
    }
}

/// Takes in what a call that answers with nothing came to, for a
/// sheet that is still open.
fn sent(world: &mut World, which: Call, came: Result<(), Refusal>) {
    let mut entry = world.resource_mut::<Entry>();
    if !entry.is_waiting() {
        return;
    }
    let email = entry.email.trim().to_string();
    match step(which, &email, came) {
        Step::Turn(sheet, words) => entry.turn(sheet, Some(words)),
        Step::Stay(why) => entry.fail(why),
        Step::Done => entry.asking = false,
        Step::SignIn => {
            // The new password signs in, which the reset did not.
            entry.password = std::mem::take(&mut entry.fresh);
            entry.again.clear();
            entry.code.clear();
            entry.sheet = Some(Sheet::SignIn);
            ask(world, Call::SignIn);
        }
    }
}

/// Takes in the username chosen: said on the stall, once it is kept.
fn renamed(world: &mut World, name: &str, came: Result<(), Refusal>) {
    if let Err(why) = came {
        return refused(world, &why);
    }
    let mut market = world.resource_mut::<Market>();
    if let Account::In(user) = &mut market.account {
        user.username = Some(name.to_string());
    }
    if let Some(me) = &mut market.me {
        me.user.username = Some(name.to_string());
    }
    let token = market.token();
    session::keep(world, token.as_deref());
    finish(world, format!("Your username is {name}."));
}

/// Takes in the password changed, and the token that came with it.
fn password_changed(
    world: &mut World,
    came: Result<Option<String>, Refusal>,
) {
    let token = match came {
        Ok(token) => token,
        Err(why) => return refused(world, &why),
    };
    if let Some(token) = token {
        world.resource_mut::<Market>().token = Some(token.clone());
        session::keep(world, Some(&token));
    }
    let fresh =
        std::mem::take(&mut world.resource_mut::<Entry>().fresh);
    vault::relock(world, fresh);
    finish(world, "Your password is changed.");
}

/// Takes in the seller terms agreed to: the page of setting up
/// payouts opens where that is what the chief set out to do.
fn agreed(
    world: &mut World,
    version: String,
    came: Result<(), Refusal>,
) {
    if let Err(why) = came {
        if why.code == "conflict" {
            // The terms changed after they were read.
            ask_terms(world);
            let mut entry = world.resource_mut::<Entry>();
            entry.fail(
                "The seller terms changed while you read them. Read \
                 them again, then agree.",
            );
            return;
        }
        return refused(world, &why);
    }
    let mut market = world.resource_mut::<Market>();
    if let Some(me) = &mut market.me {
        me.has_terms = true;
        me.terms = Some(version);
    }
    let paying = std::mem::take(&mut market.paying);
    if paying {
        wipe(world);
        ask_link(world);
    } else {
        finish(
            world,
            "You agreed to the seller terms. You can put up \
             listings now.",
        );
    }
}

/// Takes in a sign-in that went through, unless it was stopped.
fn signed_in(world: &mut World, signed: Signed) {
    if !world.resource::<Entry>().is_waiting() {
        // The chief stopped signing in: the sign-in is ended again.
        dispatch(
            world,
            async move { client::sign_out(&signed.token).await },
            |_| Answer::SignOut,
        );
        return;
    }
    take_in(world, signed);
    ask_account(world);
    ask_shelves(world);
}

/// Keeps the one signed in and their token, and asks for a username
/// if the account has none yet.
fn take_in(world: &mut World, signed: Signed) {
    let named = signed.user.username.is_some();
    let token = signed.token.clone();
    let password =
        std::mem::take(&mut world.resource_mut::<Entry>().password);
    let mut market = world.resource_mut::<Market>();
    market.server = client::server();
    market.token = Some(signed.token);
    market.account = Account::In(signed.user);
    market.said = None;
    market.data_key = None;
    wipe(world);
    session::keep(world, Some(&token));
    if !password.is_empty() {
        vault::open(world, password);
    }
    if !named {
        world.resource_mut::<Entry>().turn(
            Sheet::Rename,
            Some("Choose a username to be known by.".into()),
        );
    }
}

/// Takes in a sign-in that did not go through: a server that is not
/// answering is asked again, any other no is said on the sheet.
fn signing_failed(world: &mut World, why: &Refusal) {
    if !world.resource::<Entry>().is_waiting() {
        return;
    }
    if why.passing() {
        let mut entry = world.resource_mut::<Entry>();
        entry.said = Some(format!("{} Asking again.", why.words()));
        return retry(world, Again::SignIn, why.words());
    }
    settled(world, Again::SignIn);
    let mut entry = world.resource_mut::<Entry>();
    let email = entry.email.trim().to_string();
    match after_refused(&email, why) {
        Step::Turn(sheet, words) => entry.turn(sheet, Some(words)),
        Step::Stay(why) => entry.fail(why),
        Step::SignIn | Step::Done => {}
    }
}

/// Takes in a no to what a sheet of the account asked: a token turned
/// down signs out, and any other is said on the sheet.
fn refused(world: &mut World, why: &Refusal) {
    if why.signed_out() {
        return failed(world, why);
    }
    world.resource_mut::<Entry>().fail(why.words());
}

/// Takes in a no to what is asked of the account: a token turned
/// down signs out, and a server not answering is asked again.
fn failed(world: &mut World, why: &Refusal) {
    if why.signed_out() {
        forget(world);
        return world.resource_mut::<Market>().say(
            "Your sign-in at the bazaar ran out. Sign in again.",
            true,
        );
    }
    if why.passing() {
        return retry(world, Again::Account, why.words());
    }
    world.resource_mut::<Market>().say(why.words(), true);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn world() -> World {
        let mut world = World::new();
        world.insert_resource(Market::new("http://bazaar".into()));
        world.init_resource::<Entry>();
        world.init_resource::<Retry>();
        world.init_resource::<vault::Syncing>();
        world
    }

    /// A world where `ada` is signed in, and has agreed to nothing.
    fn signed_world() -> World {
        let mut world = world();
        let user = User {
            id: "u_1".into(),
            email: "ada@example.com".into(),
            username: Some("ada".into()),
            email_verified: true,
        };
        let mut market = world.resource_mut::<Market>();
        market.server = client::server();
        market.token = Some("hms_1".into());
        market.account = Account::In(user.clone());
        market.me = Some(Me {
            user,
            ..Me::default()
        });
        world
    }

    fn waiting(world: &mut World, sheet: Sheet) {
        let mut entry = world.resource_mut::<Entry>();
        entry.sheet = Some(sheet);
        entry.asking = true;
    }

    fn no(status: u16, code: &str, message: &str) -> Refusal {
        Refusal::new(Some(status), code, message.into())
    }

    #[test]
    fn a_sign_in_is_asked_again_while_the_server_restarts() {
        let mut world = world();
        waiting(&mut world, Sheet::SignIn);
        signing_failed(&mut world, &no(503, "internal", "Down."));
        assert!(world.resource::<Entry>().asking);
        let (again, asking, _) =
            world.resource::<Retry>().0.clone().unwrap();
        assert_eq!(again, Again::SignIn);
        assert!(!asking.out);
        signing_failed(
            &mut world,
            &no(
                401,
                "INVALID_EMAIL_OR_PASSWORD",
                "The email or the password is wrong.",
            ),
        );
        let entry = world.resource::<Entry>();
        assert!(!entry.asking);
        assert_eq!(
            entry.problem.as_deref(),
            Some("The email or the password is wrong.")
        );
        assert!(world.resource::<Retry>().0.is_none());
    }

    #[test]
    fn an_unverified_email_goes_on_to_the_code() {
        let mut world = world();
        world.resource_mut::<Entry>().email =
            " ada@example.com ".into();
        waiting(&mut world, Sheet::SignIn);
        signing_failed(
            &mut world,
            &no(403, "EMAIL_NOT_VERIFIED", "Email not verified."),
        );
        let entry = world.resource::<Entry>();
        assert_eq!(entry.sheet, Some(Sheet::Code));
        assert!(!entry.asking);
        assert!(
            entry
                .said
                .as_deref()
                .unwrap()
                .contains("ada@example.com")
        );
        assert_eq!(entry.problem, None);
    }

    #[test]
    fn making_an_account_goes_to_the_code_then_signs_in() {
        let email = "ada@example.com";
        assert!(matches!(
            step(Call::SignUp, email, Ok(())),
            Step::Turn(Sheet::Code, _)
        ));
        assert!(matches!(
            step(Call::Resend, email, Ok(())),
            Step::Turn(Sheet::Code, _)
        ));
        assert!(matches!(
            step(Call::Forgot, email, Ok(())),
            Step::Turn(Sheet::Reset, _)
        ));
        assert_eq!(step(Call::Reset, email, Ok(())), Step::SignIn);
        let taken = no(400, "USERNAME_IS_ALREADY_TAKEN", "Taken");
        assert_eq!(
            step(Call::SignUp, email, Err(taken)),
            Step::Stay(
                "That username is taken. Choose another.".into()
            )
        );
        let mut world = world();
        {
            let mut entry = world.resource_mut::<Entry>();
            entry.email = email.into();
            entry.username = "ada".into();
            entry.password = "a long password".into();
            entry.again = "a long password".into();
        }
        waiting(&mut world, Sheet::SignUp);
        sent(&mut world, Call::SignUp, Ok(()));
        let entry = world.resource::<Entry>();
        assert_eq!(entry.sheet, Some(Sheet::Code));
        // The secrets are not carried to the next sheet, but for the
        // password, which opens the vault once the code is verified.
        assert!(entry.again.is_empty());
        assert_eq!(entry.password, "a long password");
        assert_eq!(entry.username, "ada");
    }

    #[test]
    fn what_is_written_is_checked_before_it_is_asked() {
        let mut entry = Entry::default();
        assert_eq!(
            entry.check(Call::SignUp),
            Err("Type your email.")
        );
        entry.email = "ada@example.com".into();
        entry.username = "Ada Lovelace".into();
        assert!(entry.check(Call::SignUp).is_err());
        entry.username = "ada_l".into();
        entry.password = "short".into();
        assert_eq!(
            entry.check(Call::SignUp),
            Err("Make the password at least 10 characters.")
        );
        entry.password = "a long password".into();
        assert_eq!(
            entry.check(Call::SignUp),
            Err("The two passwords are not the same.")
        );
        entry.again = entry.password.clone();
        assert_eq!(entry.check(Call::SignUp), Ok(()));
        entry.code = "12345".into();
        assert!(entry.check(Call::Verify).is_err());
        entry.code = "12a456".into();
        assert!(entry.check(Call::Verify).is_err());
        entry.code = "123456".into();
        assert_eq!(entry.check(Call::Verify), Ok(()));
        // A password is changed from the one written, to a new one.
        entry.fresh = "another long one".into();
        assert!(entry.check(Call::Password).is_err());
        entry.again = entry.fresh.clone();
        assert_eq!(entry.check(Call::Password), Ok(()));
    }

    #[test]
    fn a_sheet_of_the_account_opens_only_for_the_one_signed_in() {
        let mut world = world();
        go(&mut world, Sheet::Rename);
        assert_eq!(
            world.resource::<Entry>().sheet,
            Some(Sheet::SignIn)
        );
        world.resource_mut::<Entry>().email =
            "ada@example.com".into();
        world.resource_mut::<Entry>().password = "secret".into();
        go(&mut world, Sheet::SignUp);
        let entry = world.resource::<Entry>();
        assert_eq!(entry.sheet, Some(Sheet::SignUp));
        assert_eq!(entry.email, "ada@example.com");
        assert!(entry.password.is_empty());
        let mut world = signed_world();
        go(&mut world, Sheet::Password);
        assert_eq!(
            world.resource::<Entry>().sheet,
            Some(Sheet::Password)
        );
    }

    #[test]
    fn a_stopped_sign_in_is_not_taken_in() {
        let mut world = world();
        let signed = Signed {
            token: "hms_9".into(),
            user: User::default(),
        };
        signed_in(&mut world, signed);
        assert!(!world.resource::<Market>().signed_in());
    }

    #[test]
    fn a_sign_in_without_a_username_asks_for_one() {
        let mut world = world();
        waiting(&mut world, Sheet::SignIn);
        world.resource_mut::<Entry>().password = "secret".into();
        let user = User {
            id: "u_1".into(),
            email: "ada@example.com".into(),
            ..User::default()
        };
        take_in(
            &mut world,
            Signed {
                token: "hms_1".into(),
                user,
            },
        );
        let entry = world.resource::<Entry>();
        assert_eq!(entry.sheet, Some(Sheet::Rename));
        assert!(entry.password.is_empty());
        assert!(world.resource::<Market>().signed_in());
        renamed(&mut world, "ada", Ok(()));
        assert_eq!(world.resource::<Entry>().sheet, None);
        let market = world.resource::<Market>();
        assert_eq!(
            market.user().unwrap().username.as_deref(),
            Some("ada")
        );
        assert_eq!(
            market.said,
            Some(("Your username is ada.".into(), false))
        );
    }

    #[test]
    fn a_username_taken_is_said_on_its_sheet() {
        let mut world = signed_world();
        waiting(&mut world, Sheet::Rename);
        renamed(
            &mut world,
            "ada",
            Err(no(400, "USERNAME_IS_ALREADY_TAKEN", "Taken")),
        );
        let entry = world.resource::<Entry>();
        assert_eq!(entry.sheet, Some(Sheet::Rename));
        assert!(entry.problem.as_deref().unwrap().contains("taken"));
        // A token turned down signs out instead.
        renamed(
            &mut world,
            "ada",
            Err(no(401, "unauthorized", "No.")),
        );
        assert!(!world.resource::<Market>().signed_in());
    }

    #[test]
    fn a_changed_password_keeps_the_new_token() {
        let mut world = signed_world();
        waiting(&mut world, Sheet::Password);
        password_changed(&mut world, Ok(Some("hms_2".into())));
        let market = world.resource::<Market>();
        assert_eq!(market.token.as_deref(), Some("hms_2"));
        assert_eq!(
            market.said,
            Some(("Your password is changed.".into(), false))
        );
        assert_eq!(world.resource::<Entry>().sheet, None);
    }

    #[test]
    fn seller_terms_are_read_then_agreed_then_payouts_are_asked() {
        let mut world = signed_world();
        set_up_payouts(&mut world);
        assert!(world.resource::<Market>().paying);
        assert_eq!(
            world.resource::<Entry>().sheet,
            Some(Sheet::Terms)
        );
        let terms = Terms {
            version: "2".into(),
            text: "Be fair.".into(),
        };
        answered(&mut world, Answer::Terms(Ok(terms)));
        agree(&mut world);
        // Nothing here reaches the bazaar, which is said at once.
        let entry = world.resource::<Entry>();
        assert!(entry.problem.is_some() && !entry.asking);
        // The bazaar refuses a version that is not the one in force.
        let stale = no(409, "conflict", "Not the current version.");
        agreed(&mut world, "2".into(), Err(stale));
        let entry = world.resource::<Entry>();
        assert_eq!(entry.sheet, Some(Sheet::Terms));
        assert!(entry.problem.is_some() && !entry.asking);
        agreed(&mut world, "2".into(), Ok(()));
        let market = world.resource::<Market>();
        let me = market.me.as_ref().unwrap();
        assert!(me.has_terms && me.agreed_to("2"));
        assert!(!market.paying);
        assert_eq!(world.resource::<Entry>().sheet, None);
        // Stripe's page is asked for next; nothing here reaches it.
        let (words, wrong) = market.said.clone().unwrap();
        assert!(wrong && words.contains("could not be reached"));
    }

    #[test]
    fn terms_agreed_before_are_not_the_terms_in_force() {
        let mut world = signed_world();
        let mut market = world.resource_mut::<Market>();
        let me = market.me.as_mut().unwrap();
        me.has_terms = true;
        me.terms = Some("1".into());
        market.settle_terms();
        assert!(market.me.as_ref().unwrap().has_terms);
        market.terms = Some(Terms {
            version: "2".into(),
            text: String::new(),
        });
        market.settle_terms();
        assert!(!market.me.as_ref().unwrap().has_terms);
        let me = market.me.as_mut().unwrap();
        me.terms = Some("2".into());
        market.settle_terms();
        assert!(market.me.as_ref().unwrap().has_terms);
    }

    #[test]
    fn payouts_are_said_as_stripe_has_them() {
        let none = Payouts::default();
        let begun = Payouts {
            connected: true,
            ..Payouts::default()
        };
        let ready = Payouts {
            connected: true,
            charges_enabled: true,
            payouts_enabled: true,
        };
        assert!(payout_words(none).contains("not set up"));
        assert!(payout_words(begun).contains("not ready"));
        assert!(payout_words(ready).contains("set up"));
        let mut world = signed_world();
        answered(&mut world, Answer::Paid(Ok(ready)));
        let market = world.resource::<Market>();
        assert!(market.me.as_ref().unwrap().payouts.can_charge());
        assert_eq!(
            market.said,
            Some((payout_words(ready).into(), false))
        );
    }

    #[test]
    fn signing_out_forgets_the_account_and_its_sheets() {
        let mut world = signed_world();
        world.resource_mut::<Market>().paying = true;
        waiting(&mut world, Sheet::Terms);
        sign_out(&mut world);
        let market = world.resource::<Market>();
        assert!(!market.signed_in());
        assert_eq!(market.account, Account::Out);
        assert!(market.me.is_none() && !market.paying);
        assert_eq!(world.resource::<Entry>().sheet, None);
    }
}
