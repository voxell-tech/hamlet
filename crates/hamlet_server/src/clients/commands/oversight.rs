//! A chief's commands on what waits and on what agents were allowed.

use anyhow::Result;
use diesel::prelude::*;
use hamlet_protocol::client::{Choice, Permission};
use hamlet_store::ids::{Actor, AgentId, HamletId};
use hamlet_store::schema::permission_grant;

use super::{Command, Line};
use crate::conversations::{chats, reflections};
use crate::core::Core;
use crate::realm::change::{Done, done};
use crate::society::addresses::{self, Reach};
use crate::society::authority;
use crate::society::oversight::{self, gate};
use crate::society::rejection::Rejection;

/// The commands that oversee the agents' work.
pub(super) const OVERSIGHT: &[Command] = &[
    Command {
        name: "to",
        usage: "/to <address> <instruction>",
        does: "Instruct another agent from here",
        run: |core, line| {
            core.instruct(line.here.as_ref(), &line.rest)
        },
    },
    Command {
        name: "reflect",
        usage: "/reflect",
        does: "Have the agent keep what its conversation taught it",
        run: |core, line| core.reflect(line.agent),
    },
    Command {
        name: "worker",
        usage: "/worker <task>",
        does: "Start a worker on a task in this hamlet",
        run: |core, line| {
            core.chiefs_worker(line.here.as_ref(), &line.rest)
        },
    },
    Command {
        name: "queue",
        usage: "/queue",
        does: "List what waits for you",
        run: |core, _| core.queue(),
    },
    Command {
        name: "allow",
        usage: "/allow [#wait] [reason]",
        does: "Allow what waits, this once",
        run: |core, line| core.answer_line(line, &Choice::Allow),
    },
    Command {
        name: "always",
        usage: "/always [#wait] [reason]",
        does: "Allow it, and the like from now on",
        run: |core, line| core.answer_line(line, &Choice::Always),
    },
    Command {
        name: "deny",
        usage: "/deny [#wait] [reason]",
        does: "Refuse what waits",
        run: |core, line| core.answer_line(line, &Choice::Deny),
    },
    Command {
        name: "go",
        usage: "/go [#wait] [reason]",
        does: "Carry out an instruction an agent objected to",
        run: |core, line| core.answer_line(line, &Choice::Go),
    },
    Command {
        name: "withdraw",
        usage: "/withdraw [#wait] [reason]",
        does: "Withdraw an instruction an agent objected to",
        run: |core, line| core.answer_line(line, &Choice::Withdraw),
    },
    Command {
        name: "reply",
        usage: "/reply [#wait] <text>",
        does: "Answer a question that waits",
        run: |core, line| core.answer_line(line, &Choice::Reply),
    },
    Command {
        name: "dismiss",
        usage: "/dismiss [#wait]",
        does: "Put away a fault or a question",
        run: |core, line| core.answer_line(line, &Choice::Dismiss),
    },
    Command {
        name: "grants",
        usage: "/grants",
        does: "List what agents may use for good",
        run: |core, _| core.grants(),
    },
    Command {
        name: "revoke",
        usage: "/revoke <address> <network|unconfined>",
        does: "Take back a lasting grant",
        run: |core, line| core.revoke(line.here.as_ref(), &line.rest),
    },
];

impl Core<'_, '_> {
    /// Answers a wait with `choice`: the one `#<id>` names, else the
    /// oldest of the agent `line` was said to, else the oldest of
    /// all.
    pub(super) fn answer_line(
        &mut self,
        line: &Line,
        choice: &Choice,
    ) -> Done<String> {
        let (agent, rest) = (line.agent, line.rest.as_str());
        let (named, text) = match rest.strip_prefix('#') {
            Some(after) => {
                let (id, text) = after
                    .split_once(char::is_whitespace)
                    .map_or((after, ""), |(id, text)| {
                        (id, text.trim())
                    });
                (Some(id.to_owned()), text)
            }
            None => (None, rest),
        };
        let id = match named {
            Some(id) => id,
            None => {
                let db = self.realm.store().connection();
                let open = oversight::open(db)?;
                let mine = open
                    .iter()
                    .find(|wait| wait.agent == Some(agent));
                match mine.or(open.first()) {
                    Some(wait) => wait.id.to_string(),
                    None => {
                        return Ok(Ok(
                            "Nothing waits for you.".into()
                        ));
                    }
                }
            }
        };
        let text = (!text.is_empty()).then_some(text);
        self.answer_wait(&id, choice, text, None)
    }

    pub(super) fn queue(&mut self) -> Done<String> {
        let db = self.realm.store().connection();
        let mut lines = Vec::new();
        for wait in oversight::open(db)? {
            let by = match wait.agent {
                Some(agent) => addresses::name_of(db, agent)?,
                None => "the realm".into(),
            };
            let answers = wait
                .answers()?
                .iter()
                .map(|choice| {
                    format!("/{}", oversight::Ruling::of(choice))
                })
                .collect::<Vec<_>>()
                .join(" ");
            lines.push(format!(
                "- #{} {}\n  answer with: {answers}",
                wait.id,
                oversight::line(&wait, &by, 80)
            ));
        }
        Ok(Ok(if lines.is_empty() {
            "Nothing waits for you.".into()
        } else {
            lines.join("\n")
        }))
    }

    pub(super) fn grants(&mut self) -> Done<String> {
        let db = self.realm.store().connection();
        let held = permission_grant::table
            .filter(permission_grant::revoked_at.is_null())
            .order(permission_grant::id)
            .select((
                permission_grant::agent,
                permission_grant::permission,
            ))
            .load::<(AgentId, String)>(db)?;
        let mut lines = Vec::new();
        for (agent, permission) in held {
            lines.push(format!(
                "- {} may use {permission}",
                addresses::name_of(db, agent)?
            ));
        }
        Ok(Ok(if lines.is_empty() {
            "No agent holds a lasting grant.".into()
        } else {
            lines.join("\n")
        }))
    }

    pub(super) fn revoke(
        &mut self,
        here: Option<&HamletId>,
        rest: &str,
    ) -> Done<String> {
        let mut words = rest.split_whitespace();
        let (Some(address), Some(permission)) =
            (words.next(), words.next())
        else {
            return Ok(Err(self.actions.usage("revoke")));
        };
        let Some(permission) = gate::permission(permission) else {
            return Ok(Err(self.actions.usage("revoke")));
        };
        let target = done!(self.resolve(address, here, Reach::Kept));
        let chief = self.realm.chief();
        let db = self.realm.store().connection();
        done!(authority::reaches(db, Actor::Chief(chief), target));
        let by =
            addresses::actor_name(db, Some(Actor::Chief(chief)))?;
        let name = addresses::name_of(db, target)?;
        let word = gate::word(&permission);
        Ok(Ok(
            if gate::revoke(
                db,
                target,
                &permission,
                &by,
                crate::app::clock::now(),
            )? {
                format!("{name} may no longer use {word}.")
            } else if permission == Permission::Network
                && self.env.settings.allow_net
            {
                format!(
                    "{name} holds no grant of {word}; the settings \
                     allow every agent the network."
                )
            } else {
                format!("{name} holds no grant of {word}.")
            },
        ))
    }

    /// Says `rest` to `agent` as a line that steers its running turn.
    pub(super) fn steer_turn(
        &mut self,
        agent: AgentId,
        rest: &str,
    ) -> Done<String> {
        let text = rest.trim();
        if text.is_empty() {
            return Ok(Err(self.actions.usage("steer")));
        }
        if !self.has_model(agent)? {
            return Ok(Err(Rejection::NoModelSetUp));
        }
        let chief = self.realm.chief();
        let line = self.credentials.scrub_text(text);
        let request = format!("steer:{}", uuid::Uuid::new_v4());
        self.change(Actor::Chief(chief), |cx, env| {
            chats::say_with(
                cx,
                env,
                agent,
                chief,
                &request,
                &crate::attachments::captions::Line::words(&line),
                true,
            )
        })?;
        let name = self.name_of(agent)?;
        Ok(Ok(format!("Steered {name}.")))
    }

    /// Instructs the agent `rest` begins with, from any chat.
    pub(super) fn instruct(
        &mut self,
        here: Option<&HamletId>,
        rest: &str,
    ) -> Done<String> {
        let Some((address, text)) =
            rest.split_once(char::is_whitespace)
        else {
            return Ok(Err(self.actions.usage("to")));
        };
        let text = text.trim();
        if text.is_empty() {
            return Ok(Err(self.actions.usage("to")));
        }
        let target =
            done!(self.resolve(address, here, Reach::Living));
        let chief = self.realm.chief();
        let db = self.realm.store().connection();
        done!(authority::reaches(db, Actor::Chief(chief), target));
        let line = self.credentials.scrub_text(text);
        let request = format!("to:{}", uuid::Uuid::new_v4());
        self.change(Actor::Chief(chief), |cx, env| {
            chats::say(cx, env, target, chief, &request, &line)
        })?;
        let name = self.name_of(target)?;
        Ok(Ok(format!("Told {name}.")))
    }

    pub(super) fn reflect(&mut self, agent: AgentId) -> Done<String> {
        let chief = self.realm.chief();
        let reflection =
            self.change(Actor::Chief(chief), |cx, env| {
                let conversation = chats::current(cx, env, agent)?;
                reflections::reflect(cx, conversation)
            })?;
        let name = self.name_of(agent)?;
        Ok(Ok(match reflection {
            Some(_) => format!("Told {name} to reflect."),
            None => format!("{name} is reflecting already."),
        }))
    }

    /// Starts a worker on `brief` in `here`, or outside every hamlet.
    pub(super) fn chiefs_worker(
        &mut self,
        here: Option<&HamletId>,
        brief: &str,
    ) -> Done<String> {
        if brief.is_empty() {
            return Ok(Err(self.actions.usage("worker")));
        }
        let chief = self.realm.chief();
        let db = self.realm.store().connection();
        let author =
            addresses::actor_name(db, Some(Actor::Chief(chief)))?;
        let hamlet = here.cloned();
        let brief = self.credentials.scrub_text(brief);
        let done = self.attempt(Actor::Chief(chief), |cx, env| {
            let id = done!(crate::society::workers::start(
                cx,
                crate::society::workers::Start {
                    starter: crate::society::workers::Starter::Chief(
                        chief,
                    ),
                    hamlet,
                    brief: brief.clone(),
                    tools: Vec::new(),
                    model: None,
                    waits: false,
                    call: None,
                },
            ));
            // A worker no model can run would never start.
            if !crate::conversations::models::has_model(
                cx.db,
                &env.settings,
                &env.overrides,
                id,
            )? {
                return Ok(Err(Rejection::NoModelSetUp));
            }
            crate::conversations::briefs::give(
                cx,
                env,
                id,
                &brief,
                &author,
                Some(chief),
            )?;
            Ok(Ok(id))
        })?;
        Ok(done.map(|id| {
            format!(
                "Started worker#{id}; open it to watch it and read \
                 its answer."
            )
        }))
    }

    fn name_of(&mut self, agent: AgentId) -> Result<String> {
        let db = self.realm.store().connection();
        addresses::name_of(db, agent)
    }
}
