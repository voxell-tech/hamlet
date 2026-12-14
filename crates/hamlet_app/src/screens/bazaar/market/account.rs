//! The chief at the bazaar: signing in with an email and a password
//! and out, who they are, and what they own and sell. A server that
//! is restarting is asked again for a while.

use bevy::app::{App, Update};
use bevy::ecs::resource::Resource;
use bevy::ecs::schedule::IntoScheduleConfigs;
use bevy::ecs::system::Res;
use bevy::ecs::world::World;

use crate::bazaar::market::client::{self, Refusal};
use crate::bazaar::market::lot::{Me, Owned, Signed, Sold, User};
use crate::bazaar::market::{
    self, Market, ask_shelves, call, session,
};
use crate::bazaar::shelf::now;

/// The time between asks of a server that is not answering, in
/// milliseconds.
const RETRY_EVERY: u64 = 5_000;

/// The longest a server that is not answering is asked again.
const RETRY_FOR: u64 = 2 * 60 * 1000;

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
    /// The page of signing in is open, asking for an email and a
    /// password; why the last try went wrong, if it did.
    Entering(Option<String>),
    /// Signing in is asked of the server.
    Asking,
    In(User),
}

/// What the chief wrote on the page of signing in.
#[derive(Resource, Default)]
pub(crate) struct Entry {
    pub email: String,
    pub password: String,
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
    SignOut,
    Me(Result<Me, Refusal>),
    Library(Result<Vec<Owned>, Refusal>),
    Mine(Result<Vec<Sold>, Refusal>),
}

/// Opens `url` in the browser, if it is a web address.
pub(crate) fn browse(_world: &mut World, url: &str) {
    if url.starts_with("https://") || url.starts_with("http://") {
        hamlet_desktop::open::browse(url);
    }
}

/// Opens the page the chief signs in from.
pub(crate) fn enter(world: &mut World) {
    let mut market = world.resource_mut::<Market>();
    if !market.signed_in() {
        market.account = Account::Entering(None);
    }
}

/// Stops signing in, and forgets what was written for it.
pub(crate) fn cancel(world: &mut World) {
    let mut market = world.resource_mut::<Market>();
    if !market.signed_in() {
        market.account = Account::Out;
    }
    wipe(world);
}

/// Forgets the email and the password written, and what is asked
/// again.
fn wipe(world: &mut World) {
    *world.resource_mut::<Entry>() = Entry::default();
    world.resource_mut::<Retry>().0 = None;
}

/// Signs in with what was written on the page.
pub(crate) fn sign_in(world: &mut World) {
    let entry = world.resource::<Entry>();
    let (email, password) =
        (entry.email.trim().to_string(), entry.password.clone());
    let mut market = world.resource_mut::<Market>();
    if email.is_empty() || password.is_empty() {
        market.account = Account::Entering(Some(
            "Write the email and the password of your account."
                .into(),
        ));
        return;
    }
    market.account = Account::Asking;
    world.resource_mut::<Retry>().0 = None;
    ask_sign_in(world, email, password);
}

fn ask_sign_in(world: &mut World, email: String, password: String) {
    call(
        world,
        async move { client::sign_in(&email, &password).await },
        |answer| market::Answer::Account(Answer::SignIn(answer)),
    );
}

/// Signs out of the bazaar.
pub(crate) fn sign_out(world: &mut World) {
    if let Some(token) = world.resource::<Market>().token() {
        // The server forgets the token too; nothing waits for it.
        call(
            world,
            async move { client::sign_out(&token).await },
            |_| market::Answer::Account(Answer::SignOut),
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
    market.library.clear();
    market.mine.clear();
    for detail in market.details.values_mut() {
        detail.owned = false;
    }
    wipe(world);
    session::keep(world, None);
}

/// Asks who is signed in, what they own and what they sell.
pub(crate) fn ask_account(world: &mut World) {
    let Some(token) = world.resource::<Market>().token() else {
        return;
    };
    let kept = token.clone();
    call(world, async move { client::me(&kept).await }, |answer| {
        market::Answer::Account(Answer::Me(answer))
    });
    let kept = token.clone();
    call(
        world,
        async move { client::library(&kept).await },
        |answer| market::Answer::Account(Answer::Library(answer)),
    );
    call(
        world,
        async move { client::mine(&token).await },
        |answer| market::Answer::Account(Answer::Mine(answer)),
    );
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
                world.resource_mut::<Market>().account =
                    Account::Entering(Some(words));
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
        Answer::SignIn(Ok(signed)) => signed_in(world, signed),
        Answer::SignIn(Err(why)) => signing_failed(world, &why),
        Answer::SignOut => {}
        Answer::Me(Ok(me)) => {
            settled(world, Again::Account);
            let mut market = world.resource_mut::<Market>();
            if market.signed_in() {
                market.account = Account::In(me.user.clone());
                market.me = Some(me);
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
            if market.signed_in() {
                market.mine = sold;
            }
        }
        Answer::Me(Err(why))
        | Answer::Library(Err(why))
        | Answer::Mine(Err(why)) => failed(world, &why),
    }
}

/// Takes in a sign-in that went through, unless it was stopped.
fn signed_in(world: &mut World, signed: Signed) {
    let asked = world.resource::<Market>().account == Account::Asking;
    if !asked {
        // The chief stopped signing in: the sign-in is ended again.
        call(
            world,
            async move { client::sign_out(&signed.token).await },
            |_| market::Answer::Account(Answer::SignOut),
        );
        return;
    }
    let token = signed.token.clone();
    let mut market = world.resource_mut::<Market>();
    market.server = client::server();
    market.token = Some(signed.token);
    market.account = Account::In(signed.user);
    wipe(world);
    session::keep(world, Some(&token));
    ask_account(world);
    ask_shelves(world);
}

/// Takes in a sign-in that did not go through: a server that is not
/// answering is asked again, any other no is said on the page.
fn signing_failed(world: &mut World, why: &Refusal) {
    if world.resource::<Market>().account != Account::Asking {
        return;
    }
    if why.passing() {
        return retry(world, Again::SignIn, why.words());
    }
    settled(world, Again::SignIn);
    world.resource_mut::<Market>().account =
        Account::Entering(Some(why.words()));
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
        world
    }

    #[test]
    fn a_sign_in_is_asked_again_while_the_server_restarts() {
        let mut world = world();
        world.resource_mut::<Market>().account = Account::Asking;
        let down =
            Refusal::new(Some(503), "internal", "Down.".into());
        signing_failed(&mut world, &down);
        assert_eq!(
            world.resource::<Market>().account,
            Account::Asking
        );
        let (again, asking, _) =
            world.resource::<Retry>().0.clone().unwrap();
        assert_eq!(again, Again::SignIn);
        assert!(!asking.out);
        let no = Refusal::new(
            Some(401),
            "INVALID_EMAIL_OR_PASSWORD",
            "The email or the password is wrong.".into(),
        );
        signing_failed(&mut world, &no);
        assert_eq!(
            world.resource::<Market>().account,
            Account::Entering(Some(
                "The email or the password is wrong.".into()
            ))
        );
        assert!(world.resource::<Retry>().0.is_none());
    }
}
