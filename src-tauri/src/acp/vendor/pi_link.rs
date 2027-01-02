//! What the Pi adapter and the launchers of its sessions say to each other.

use super::*;

impl Pi {
    pub(super) fn forget(&mut self, session: &str) {
        self.drop_asked(session);
        if let Some(conn) = self.chats.remove(session).and_then(|c| c.conn) {
            self.links.remove(&conn);
        }
    }

    pub(super) fn drop_asked(&mut self, session: &str) {
        let gone: Vec<String> = self
            .asked
            .iter()
            .filter(|(_, (s, _))| s == session)
            .map(|(k, _)| k.clone())
            .collect();
        for key in gone {
            if let Some((
                _,
                Asked::Gate(conn, q) | Asked::Form(conn, q, ..) | Asked::Fallback(conn, q, _),
            )) = self.asked.remove(&key)
            {
                self.send(conn, json!({ "t": "answer", "q": q }));
            }
        }
    }

    pub(super) fn ask(
        &mut self,
        out: &mut Out,
        session: &str,
        method: &str,
        mut params: Value,
        asked: Asked,
    ) {
        let id = self.id();
        params["sessionId"] = json!(session);
        self.asked
            .insert(id.to_string(), (session.to_string(), asked));
        out.host.push(call(id, method, params));
    }

    pub(super) fn ask_trust(&mut self, out: &mut Out, session: &str) {
        let cwd = self
            .chats
            .get(session)
            .map(|c| plain(&c.given.cwd))
            .unwrap_or_default();
        log::info!("[acp-pi] asking for trust in a folder");
        let mut form = ask::trust_form(
            "This folder has project settings, skills or extensions that can run code. Pi keeps them off until you trust the folder.",
            &cwd,
        );
        object(&mut form, "_meta").insert(TRANSLATED.into(), json!(true));
        self.ask(
            out,
            session,
            "elicitation/create",
            form,
            Asked::Trust(session.to_string()),
        );
    }

    pub(super) fn job(&mut self, conn: u64, mut body: Value, job: Job) {
        self.next += 1;
        body["q"] = json!(self.next);
        self.jobs.insert(self.next, (conn, job));
        self.send(conn, body);
    }

    pub(super) fn release(&mut self, out: &mut Out, session: &str) {
        if let Some(frame) = self.chats.get_mut(session).and_then(|c| c.waiting.take()) {
            self.prompt(out, session, frame);
        }
    }

    pub(super) fn answered(&mut self, out: &mut Out, asked: Asked, frame: &Value) {
        match asked {
            Asked::Gate(conn, q) => {
                let allow = pi_ask::chosen(frame) == Some("allow");
                self.send(conn, json!({ "t": "answer", "q": q, "allow": allow }));
            }
            Asked::Form(conn, q, dialog, read) => {
                if frame.get("error").is_some() {
                    let session = self
                        .links
                        .get(&conn)
                        .and_then(|l| l.session.clone())
                        .unwrap_or_default();
                    let id = format!("pi-ui-{conn}-{q}");
                    match pi_ask::fallback(&session, &id, &dialog) {
                        Some(params) => self.ask(
                            out,
                            &session,
                            "session/request_permission",
                            params,
                            Asked::Fallback(conn, q, dialog),
                        ),
                        None => self.send(conn, json!({ "t": "answer", "q": q })),
                    }
                    return;
                }
                let answer = read(&Answered::of(frame));
                self.send(conn, json!({ "t": "answer", "q": q, "answer": answer }));
            }
            Asked::Fallback(conn, q, dialog) => {
                let answer = pi_ask::fallback_answer(&dialog, frame);
                self.send(conn, json!({ "t": "answer", "q": q, "answer": answer }));
            }
            Asked::Trust(session) => {
                let said = Answered::of(frame);
                let Some(chat) = self.chats.get_mut(&session) else {
                    return;
                };
                // Unanswered, it is asked again with the next prompt.
                if frame.get("error").is_none() && said.action == Action::Cancel {
                    return self.release(out, &session);
                }
                chat.trust_open = false;
                if frame.get("error").is_some() {
                    return self.release(out, &session);
                }
                let trusted = ask::trusts(&said);
                log::info!("[acp-pi] folder trust answered (trusted={trusted})");
                let trust = json!({ "cwd": chat.given.cwd, "trusted": trusted, "remember": true });
                match chat.conn {
                    Some(conn) => self.job(
                        conn,
                        json!({ "t": "trust", "trust": trust }),
                        Job::Trust(session),
                    ),
                    None => self.release(out, &session),
                }
            }
        }
    }

    pub(in crate::acp::vendor) fn heard(&mut self, Heard { conn, mut body }: Heard) -> Out {
        let mut out = Out::default();
        let q = body["q"].clone();
        let session = self.links.get(&conn).and_then(|l| l.session.clone());
        match text(&body, "t").unwrap_or_default() {
            "hello" => {
                self.hello(conn, &body);
                self.next_opening(&mut out);
            }
            "bound" => {
                if let (Some(link), Some(id)) = (self.links.get_mut(&conn), text(&body, "session"))
                {
                    if link.session.is_none() {
                        link.session = Some(id.to_string());
                        if !link.given.side {
                            if let Some(chat) = self.chats.get_mut(id) {
                                chat.conn = Some(conn);
                                chat.trust_open |= link.trust_open;
                                let mode = chat.given.mode;
                                self.send(conn, json!({ "t": "mode", "mode": mode }));
                            }
                        }
                    }
                }
            }
            "ready" => {
                // An extension of the user's own decided.
                if body["trusted"] == true {
                    if let Some(link) = self.links.get_mut(&conn) {
                        link.trust_open = false;
                    }
                    if let Some(chat) = session.and_then(|s| self.chats.get_mut(&s)) {
                        chat.trust_open = false;
                    }
                }
            }
            "ask" => {
                let Some(session) = session else {
                    self.send(conn, json!({ "t": "answer", "q": q }));
                    return out;
                };
                if body["op"] == "gate" {
                    let params = pi_ask::permission(&session, &body);
                    self.ask(
                        &mut out,
                        &session,
                        "session/request_permission",
                        params,
                        Asked::Gate(conn, q),
                    );
                    return out;
                }
                let dialog = body["dialog"].take();
                match pi_ask::form(&dialog) {
                    Some((mut form, read)) if self.role != Role::Headless => {
                        object(&mut form, "_meta").insert(TRANSLATED.into(), json!(true));
                        self.ask(
                            &mut out,
                            &session,
                            "elicitation/create",
                            form,
                            Asked::Form(conn, q, dialog, read),
                        );
                    }
                    _ => self.send(conn, json!({ "t": "answer", "q": q })),
                }
            }
            "reply" => {
                if let Some((_, job)) = q.as_u64().and_then(|q| self.jobs.remove(&q)) {
                    self.done(&mut out, job, &body);
                }
            }
            "gone" => {
                self.links.remove(&conn);
                let lost: Vec<u64> = self
                    .jobs
                    .iter()
                    .filter(|(_, j)| j.0 == conn)
                    .map(|(q, _)| *q)
                    .collect();
                for q in lost {
                    if let Some((_, job)) = self.jobs.remove(&q) {
                        self.done(
                            &mut out,
                            job,
                            &json!({ "error": "Pi stopped before it answered." }),
                        );
                    }
                }
                if let Some(session) = session {
                    self.asked
                        .retain(|_, (s, a)| *s != session || matches!(a, Asked::Trust(_)));
                    if let Some(chat) = self
                        .chats
                        .get_mut(&session)
                        .filter(|c| c.conn == Some(conn))
                    {
                        chat.conn = None;
                    }
                }
            }
            _ => {}
        }
        out
    }

    /// A new Pi process does not say which request started it.
    pub(super) fn busy(&self, cwd: &Path) -> bool {
        self.openings.iter().any(|o| {
            o.session.is_none()
                && o.claimed.is_none()
                && o.queued.is_none()
                && same_dir(&o.given.cwd, cwd)
        })
    }

    pub(super) fn next_opening(&mut self, out: &mut Out) {
        for at in 0..self.openings.len() {
            if self.openings[at].queued.is_some() && !self.busy(&self.openings[at].given.cwd) {
                out.agent.extend(self.openings[at].queued.take());
            }
        }
    }

    /// The launcher of a session that opened. Its own word may come later.
    pub(super) fn link_of(&mut self, claimed: Option<u64>, session: &str) -> Option<(u64, bool)> {
        let conn = claimed.filter(|c| self.links.contains_key(c)).or_else(|| {
            let known = |(c, l): (&u64, &Link)| {
                (!l.given.side && l.session.as_deref() == Some(session)).then_some(*c)
            };
            self.links.iter().filter_map(known).max()
        })?;
        let link = self.links.get_mut(&conn)?;
        link.session.get_or_insert_with(|| session.to_string());
        Some((conn, link.trust_open))
    }

    pub(super) fn hello(&mut self, conn: u64, body: &Value) {
        let cwd = PathBuf::from(text(body, "cwd").unwrap_or_default());
        let known = text(body, "session");
        let reopens = body["file"].is_string();
        let at = self.openings.iter().position(|o| {
            o.claimed.is_none()
                && o.queued.is_none()
                && match &o.session {
                    Some(s) => {
                        reopens && known.is_none_or(|k| k == s) && same_dir(&o.given.cwd, &cwd)
                    }
                    None => !reopens && same_dir(&o.given.cwd, &cwd),
                }
        });
        let (given, session) = match at {
            Some(at) => {
                let open = &mut self.openings[at];
                open.claimed = Some(conn);
                (open.given.clone(), open.session.clone())
            }
            // pi-acp starts a crashed Pi again by itself.
            None => match known.and_then(|k| Some((k, self.chats.get(k)?))) {
                Some((k, chat)) => (chat.given.clone(), Some(k.to_string())),
                None => {
                    log::warn!("[acp-pi] refused a Pi process no request asked for");
                    self.send(
                        conn,
                        json!({ "t": "refuse", "error": "no session waits for this process" }),
                    );
                    return;
                }
            },
        };
        let (servers, host) = pi_setup::servers(&self.env, &given.cwd, &given.servers);
        let mut args: Vec<String> = Vec::new();
        let mut add = |more: &[&str]| args.extend(more.iter().map(|a| a.to_string()));
        if given.strict {
            add(&["--no-extensions", "--no-approve"]);
            if servers.is_empty() {
                if given.tools.is_empty() {
                    add(&["--no-tools"]);
                } else {
                    add(&["--tools", &given.tools.join(",")]);
                }
            } else {
                // Older Pi has no `--tools` pattern for one server, so the
                // extension refuses every other tool.
                add(&[
                    "-e",
                    "builtin:mcp",
                    "-e",
                    "builtin:codemode",
                    "-e",
                    "builtin:tool-search",
                ]);
            }
        }
        if given.side {
            add(&["--no-extensions"]);
        }
        if given.throwaway {
            add(&["--no-session"]);
        }
        let trust = if given.strict || given.side {
            Trust::Settled
        } else {
            pi_setup::trust(&self.env, &given.cwd)
        };
        // The host opens the chats in the home of a crew member, and nobody is
        // there to ask. Files can come there from anywhere.
        let trust =
            if trust == Trust::Open && crate::crew::is_home(&pi_setup::canonical(&given.cwd)) {
                log::info!("[acp-pi] the project settings in a crew member's home stay off");
                Trust::Inherited(false)
            } else {
                trust
            };
        let decided = match trust {
            Trust::Inherited(said) => json!({ "cwd": cwd, "trusted": said, "remember": false }),
            _ => Value::Null,
        };
        let trust_open = trust == Trust::Open && self.role == Role::Chat;
        log::info!(
            "[acp-pi] starting Pi with {} MCP server(s) in mode {}",
            servers.len(),
            given.mode
        );
        self.send(
            conn,
            json!({
                "t": "config",
                "mode": given.mode,
                "strict": given.strict,
                "tools": given.tools,
                "legacyPaths": self.program.as_deref().is_some_and(|p| pi_setup::legacy_paths(Path::new(p))),
                "dialogs": true,
                "servers": servers,
                "systemPrompt": given.prompt.as_ref().filter(|_| host),
                "trust": decided,
                "args": args,
            }),
        );
        if let Some(chat) = session
            .as_ref()
            .filter(|_| !given.side)
            .and_then(|s| self.chats.get_mut(s))
        {
            chat.conn = Some(conn);
            chat.trust_open = trust_open;
        }
        self.links.insert(
            conn,
            Link {
                given,
                session,
                trust_open,
            },
        );
    }

    pub(super) fn close_side(&mut self, out: &mut Out, session: &str) {
        let own = self.id();
        self.waits.insert(own.to_string(), Wait::Ignore);
        out.agent
            .push(call(own, "session/close", json!({ "sessionId": session })));
    }

    pub(super) fn done(&mut self, out: &mut Out, job: Job, body: &Value) {
        let error = text(body, "error");
        match job {
            Job::Trust(session) => {
                if let Some(chat) = self.chats.get_mut(&session).filter(|_| error.is_none()) {
                    let commands = wire::with_commands(&chat.listed, list(body, "commands"));
                    chat.learn(&commands);
                    out.update(&session, json!({ "sessionUpdate": "available_commands_update", "availableCommands": commands }));
                }
                self.release(out, &session);
            }
            Job::Read(id, session) => {
                self.close_side(out, &session);
                match error {
                    Some(why) => out.host.push(fail(id, INTERNAL, why)),
                    None => {
                        wire::history(list(body, "entries"))
                            .into_iter()
                            .for_each(|u| out.update(&session, u));
                        out.host.push(reply(id, json!({})));
                    }
                }
            }
            Job::Fork(id, session) => {
                self.close_side(out, &session);
                match (error, text(body, "session")) {
                    (None, Some(fork)) => {
                        log::info!("[acp-pi] forked a session");
                        self.released.insert(fork.to_string());
                        out.host.push(reply(id, json!({ "sessionId": fork })));
                    }
                    (why, _) => {
                        log::warn!("[acp-pi] the fork failed");
                        out.host
                            .push(fail(id, INTERNAL, why.unwrap_or("Pi made no fork.")));
                    }
                }
            }
        }
    }

    pub(super) fn update(&mut self, out: &mut Out, mut frame: Value) {
        let session = text(&frame["params"], "sessionId")
            .unwrap_or_default()
            .to_string();
        let Some(chat) = self.chats.get_mut(&session) else {
            // History read for a fork is not shown.
            if !self.links.values().any(|l| l.given.side) {
                out.host.push(frame);
            }
            return;
        };
        let update = &mut frame["params"]["update"];
        if let Some(meta) = update.get_mut("_meta").and_then(Value::as_object_mut) {
            meta.remove(crate::acp::session_trace::SIGNAL);
        }
        match text(update, "sessionUpdate").unwrap_or_default() {
            "current_mode_update" => return,
            "config_option_update" => wire::tidy_options(&mut update["configOptions"]),
            "available_commands_update" => {
                let listed = list(update, "availableCommands").to_vec();
                chat.learn(&listed);
            }
            "tool_call" | "tool_call_update" => {
                let cwd = chat.given.cwd.clone();
                chat.calls.rewrite(update, &cwd);
            }
            "agent_message_chunk" => {
                let said = update["content"]["text"].as_str();
                if said.is_some() && said == chat.banner.as_deref() {
                    chat.banner = None;
                    return;
                }
                if !chat.replaying {
                    let mut updates = Vec::new();
                    let taken = chat.notices.take(update, &mut updates);
                    updates.into_iter().for_each(|u| out.update(&session, u));
                    if taken {
                        return;
                    }
                }
            }
            "session_info_update" => {
                let Some(title) = text(update, "title").map(str::to_string) else {
                    if update.get("title").is_none() {
                        if update.pointer("/_meta/piAcp/running") == Some(&json!(false))
                            && !chat.turn
                        {
                            out.update(&session, wire::signal(json!({ "ended": true })));
                        }
                        return;
                    }
                    out.host.push(frame);
                    return;
                };
                let shown = match chat.title.take() {
                    Some((made, shown)) if made == title => shown,
                    other => {
                        chat.title = other;
                        wire::clean_title(&title)
                    }
                };
                match shown {
                    Some(shown) => update["title"] = json!(shown),
                    None => return,
                }
            }
            _ => {}
        }
        out.host.push(frame);
    }
}
