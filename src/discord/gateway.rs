use super::convert;
use crate::{
    app::AppEvent as Event,
    models::{Room, User as UiUser},
};
use serenity::{all::*, async_trait};
use std::{collections::HashMap, time::Duration};
use tokio::sync::{Mutex, mpsc::Sender};

#[derive(Default)]
pub(super) struct ShardLinks {
    connected: HashMap<ShardId, bool>,
    online: bool,
}

pub(super) struct Gateway {
    pub events: Sender<Event>,
    pub bot: UserId,
    pub links: Mutex<ShardLinks>,
    #[cfg(feature = "voice")]
    pub voice: Option<crate::voice::VoiceBridge>,
}

impl Gateway {
    async fn emit(&self, event: Event) {
        let _ = self.events.send(event).await;
    }

    async fn shard_connected(&self, shard: ShardId, ready: bool) {
        // A Ready or Resume applies to just one shard. Serialize these
        // infrequent notifications so a different shard cannot reopen
        // operations or the microphone during an ongoing outage.
        let mut links = self.links.lock().await;
        let was_ready = links.connected.insert(shard, ready);
        // A heartbeat failure or fast Resume can bypass Serenity's stage
        // callback. The second Ready/Resume is itself evidence of a gap.
        if ready && was_ready == Some(true) {
            self.publish(&mut links, false).await;
        }
        let online = links.connected.values().all(|&up| up);
        self.publish(&mut links, online).await;
    }

    async fn publish(&self, links: &mut ShardLinks, online: bool) {
        if online == links.online {
            return;
        }
        links.online = online;
        #[cfg(feature = "voice")]
        if let Some(v) = &self.voice {
            v.gateway(online);
        }
        self.emit(Event::Connected(online)).await;
    }

    // Restarted runners can disappear without emitting a stage change.
    // Poll for loss only. A replacement must still send Ready or Resume.
    pub async fn monitor(&self, manager: &ShardManager) {
        let mut timer = tokio::time::interval(Duration::from_millis(100));
        timer.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
        loop {
            timer.tick().await;
            self.check_runners(&manager.runners).await;
        }
    }

    async fn check_runners(&self, runners: &Mutex<HashMap<ShardId, ShardRunnerInfo>>) {
        let mut links = self.links.lock().await;
        let Ok(runners) = runners.try_lock() else {
            return;
        };
        for (shard, connected) in &mut links.connected {
            *connected &= runners
                .get(shard)
                .is_some_and(|r| r.stage == ConnectionStage::Connected);
        }
        drop(runners);
        if links.connected.values().any(|&up| !up) {
            self.publish(&mut links, false).await;
        }
    }

    async fn catalog(&self, ctx: &Context, id: GuildId) {
        let snapshot = ctx.cache.guild(id).map(|g| convert::catalog(&g, self.bot));
        if let Some((g, rooms)) = snapshot {
            #[cfg(feature = "voice")]
            if let Some(v) = &self.voice {
                v.permissions(id, &rooms);
            }
            self.emit(Event::Catalog(Box::new(g), rooms)).await;
        }
    }

    async fn thread_changed(&self, ctx: &Context, c: &GuildChannel) {
        let room = ctx
            .cache
            .guild(c.guild_id)
            .and_then(|g| convert::visible_room(&g, self.bot, c));
        self.emit(room.map_or(Event::RoomRemoved(c.id), Event::ThreadChanged))
            .await;
    }

    async fn reaction(&self, r: Reaction, add: Option<bool>) {
        self.emit(Event::Reaction {
            channel: r.channel_id,
            message: r.message_id,
            emoji: Some(r.emoji.to_string()),
            add,
            mine: r.user_id == Some(self.bot),
        })
        .await;
    }
}

#[async_trait]
impl EventHandler for Gateway {
    async fn ready(&self, _: Context, ready: Ready) {
        if !ready.user.bot || ready.user.id != self.bot {
            self.emit(Event::Fatal(
                "Gateway did not authenticate the requested bot",
            ))
            .await;
            return;
        }
        // A fresh Identify after an outage replaces a shard's list. A
        // successful Resume instead replays changes for the old list.
        let (shard, total) = ready.shard.map_or((0, 1), |s| (s.id.0, s.total));
        self.emit(Event::GuildList {
            shard,
            total,
            guilds: ready.guilds.into_iter().map(|g| g.id).collect(),
        })
        .await;
        self.shard_connected(ShardId(shard), true).await;
    }
    async fn resume(&self, ctx: Context, _: ResumedEvent) {
        self.shard_connected(ctx.shard_id, true).await;
    }

    async fn shard_stage_update(&self, _: Context, event: ShardStageUpdateEvent) {
        if event.old == ConnectionStage::Connected && event.new != ConnectionStage::Connected {
            self.shard_connected(event.shard_id, false).await;
        }
    }

    async fn guild_create(&self, ctx: Context, mut guild: Guild, _: Option<bool>) {
        let id = guild.id;
        // A REST fallback fills this snapshot only. Still request members
        // so the shared Serenity cache can authorize later REST/voice work.
        let missing_bot = !guild.members.contains_key(&self.bot);
        let incomplete = missing_bot || guild.members.len() < guild.member_count as usize;
        if missing_bot && let Ok(me) = ctx.http.get_member(id, self.bot).await {
            guild.members.insert(self.bot, me);
        }
        let (guild, rooms) = convert::snapshot(&guild, self.bot);
        #[cfg(feature = "voice")]
        if let Some(v) = &self.voice {
            v.permissions(id, &rooms);
        }
        self.emit(Event::GuildLoaded(Box::new(guild), rooms)).await;
        if incomplete {
            ctx.shard
                .chunk_guild(id, None, true, ChunkGuildFilter::None, None);
        }
    }

    async fn guild_delete(&self, _: Context, g: UnavailableGuild, _: Option<Guild>) {
        #[cfg(feature = "voice")]
        if let Some(v) = &self.voice {
            v.permissions(g.id, &[]);
        }
        self.emit(if g.unavailable {
            Event::GuildUnavailable(g.id)
        } else {
            Event::GuildRemoved(g.id)
        })
        .await;
    }

    async fn guild_update(&self, ctx: Context, _: Option<Guild>, g: PartialGuild) {
        self.catalog(&ctx, g.id).await;
    }

    async fn guild_members_chunk(&self, ctx: Context, c: GuildMembersChunkEvent) {
        if c.members.contains_key(&self.bot) {
            self.catalog(&ctx, c.guild_id).await;
        }
        let members = c.members.values().map(convert::member).collect();
        let presence = c
            .presences
            .unwrap_or_default()
            .into_iter()
            .map(|p| (p.user.id, convert::presence(p.status)))
            .collect();
        self.emit(Event::Members {
            guild: c.guild_id,
            members,
            presence,
            joined: false,
        })
        .await;
    }

    async fn guild_member_addition(&self, _: Context, m: Member) {
        self.emit(Event::Members {
            guild: m.guild_id,
            members: vec![convert::member(&m)],
            presence: vec![],
            joined: true,
        })
        .await;
    }

    async fn guild_member_update(
        &self,
        ctx: Context,
        _: Option<Member>,
        new: Option<Member>,
        ev: GuildMemberUpdateEvent,
    ) {
        if ev.user.id == self.bot {
            self.catalog(&ctx, ev.guild_id).await;
        }
        let member = new.as_ref().map(convert::member).or_else(|| {
            ctx.cache
                .guild(ev.guild_id)?
                .members
                .get(&ev.user.id)
                .map(convert::member)
        });
        if let Some(m) = member {
            self.emit(Event::Members {
                guild: ev.guild_id,
                members: vec![m],
                presence: vec![],
                joined: false,
            })
            .await;
        }
    }

    async fn guild_member_removal(&self, _: Context, id: GuildId, u: User, _: Option<Member>) {
        self.emit(Event::MemberLeft(id, u.id)).await;
    }

    async fn presence_update(&self, _: Context, p: Presence) {
        if let Some(id) = p.guild_id {
            self.emit(Event::Presence(id, p.user.id, convert::presence(p.status)))
                .await;
        }
    }

    async fn voice_state_update(&self, _: Context, _: Option<VoiceState>, v: VoiceState) {
        if let Some(gid) = v.guild_id {
            let participant = convert::participant(&v);
            #[cfg(feature = "voice")]
            if v.user_id == self.bot
                && let Some(bridge) = &self.voice
            {
                bridge.participant(gid, participant);
            }
            self.emit(Event::Participant(gid, v.user_id, participant))
                .await;
        }
    }

    async fn channel_create(&self, ctx: Context, c: GuildChannel) {
        self.catalog(&ctx, c.guild_id).await;
    }
    async fn category_create(&self, ctx: Context, c: GuildChannel) {
        self.catalog(&ctx, c.guild_id).await;
    }
    async fn channel_update(&self, ctx: Context, _: Option<GuildChannel>, c: GuildChannel) {
        self.catalog(&ctx, c.guild_id).await;
    }
    async fn channel_delete(&self, ctx: Context, c: GuildChannel, _: Option<Vec<Message>>) {
        self.catalog(&ctx, c.guild_id).await;
    }
    async fn category_delete(&self, ctx: Context, c: GuildChannel) {
        self.catalog(&ctx, c.guild_id).await;
    }
    async fn guild_role_create(&self, ctx: Context, r: Role) {
        self.catalog(&ctx, r.guild_id).await;
    }
    async fn guild_role_update(&self, ctx: Context, _: Option<Role>, r: Role) {
        self.catalog(&ctx, r.guild_id).await;
    }
    async fn guild_role_delete(&self, ctx: Context, g: GuildId, _: RoleId, _: Option<Role>) {
        self.catalog(&ctx, g).await;
    }
    async fn thread_create(&self, ctx: Context, c: GuildChannel) {
        self.thread_changed(&ctx, &c).await;
    }
    async fn thread_update(&self, ctx: Context, _: Option<GuildChannel>, c: GuildChannel) {
        self.thread_changed(&ctx, &c).await;
    }
    async fn thread_delete(&self, _: Context, c: PartialGuildChannel, _: Option<GuildChannel>) {
        self.emit(Event::RoomRemoved(c.id)).await;
    }
    async fn thread_list_sync(&self, ctx: Context, ts: ThreadListSyncEvent) {
        let Some(rooms) = ctx.cache.guild(ts.guild_id).map(|g| {
            let (_, parents) = convert::catalog(&g, self.bot);
            convert::thread_list(&parents, self.bot, &ts.threads, &ts.members)
        }) else {
            return;
        };
        self.emit(Event::Threads(ts.guild_id, ts.channel_ids, rooms))
            .await;
    }
    async fn thread_members_update(&self, _: Context, ts: ThreadMembersUpdateEvent) {
        if ts.removed_member_ids.contains(&self.bot) {
            self.emit(Event::ThreadMembership(ts.guild_id, ts.id, false))
                .await;
        } else if ts.added_members.iter().any(|m| m.user_id == self.bot) {
            self.emit(Event::ThreadMembership(ts.guild_id, ts.id, true))
                .await;
        }
    }

    async fn message(&self, _: Context, m: Message) {
        if m.guild_id.is_none() && m.author.id != self.bot {
            self.emit(Event::Discovered(Room::dm(
                m.channel_id,
                &convert::user(&m.author),
            )))
            .await;
        }
        self.emit(Event::Incoming(convert::message(&m))).await;
    }

    async fn message_update(
        &self,
        _: Context,
        _: Option<Message>,
        new: Option<Message>,
        ev: MessageUpdateEvent,
    ) {
        if let Some(m) = new {
            self.emit(Event::Updated(convert::message(&m))).await;
        } else if ev.content.is_some() || ev.attachments.is_some() || ev.reactions.is_some() {
            self.emit(Event::MessagePatch {
                channel: ev.channel_id,
                id: ev.id,
                body: ev.content,
                attachments: ev
                    .attachments
                    .map(|list| list.into_iter().map(|a| (a.filename, a.url)).collect()),
                reactions: ev
                    .reactions
                    .map(|list| list.iter().map(convert::reaction).collect()),
            })
            .await;
        }
    }

    async fn message_delete(&self, _: Context, ch: ChannelId, id: MessageId, _: Option<GuildId>) {
        self.emit(Event::Deleted(ch, id)).await;
    }
    async fn message_delete_bulk(
        &self,
        _: Context,
        ch: ChannelId,
        ids: Vec<MessageId>,
        _: Option<GuildId>,
    ) {
        for id in ids {
            self.emit(Event::Deleted(ch, id)).await;
        }
    }
    async fn reaction_add(&self, _: Context, r: Reaction) {
        self.reaction(r, Some(true)).await;
    }
    async fn reaction_remove(&self, _: Context, r: Reaction) {
        self.reaction(r, Some(false)).await;
    }
    async fn reaction_remove_all(&self, _: Context, channel: ChannelId, message: MessageId) {
        self.emit(Event::Reaction {
            channel,
            message,
            emoji: None,
            add: None,
            mine: false,
        })
        .await;
    }
    async fn reaction_remove_emoji(&self, _: Context, r: Reaction) {
        self.reaction(r, None).await;
    }
    async fn typing_start(&self, ctx: Context, ev: TypingStartEvent) {
        let user = ev
            .member
            .as_ref()
            .map(|m| convert::member(m).user)
            .or_else(|| ctx.cache.user(ev.user_id).map(|u| convert::user(&u)))
            .unwrap_or_else(|| UiUser::unnamed(ev.user_id));
        self.emit(Event::Typing(ev.channel_id, user)).await;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn gateway() -> (Gateway, tokio::sync::mpsc::Receiver<Event>) {
        let (events, rx) = tokio::sync::mpsc::channel(16);
        let gateway = Gateway {
            events,
            bot: crate::mock::BOT,
            links: Mutex::default(),
            #[cfg(feature = "voice")]
            voice: None,
        };
        (gateway, rx)
    }

    #[tokio::test]
    async fn repeated_ready_without_a_stage_change_still_mutes_and_refreshes() {
        let (gateway, mut rx) = gateway();
        let mut app = crate::mock::demo();
        app.call.unmuted = true;
        app.call.transmitting = true;
        assert!(app.call.gate.start());
        gateway.shard_connected(ShardId(0), true).await;
        assert!(matches!(rx.try_recv(), Ok(Event::Connected(true))));
        // The runner re-identified after a failed heartbeat. No stage
        // callback was delivered before the second Ready.
        gateway.shard_connected(ShardId(0), true).await;
        let mut effects = vec![];
        while let Ok(event) = rx.try_recv() {
            effects.extend(app.observe(event));
        }
        assert!(!app.call.unmuted && app.call.gate.ticket().is_none());
        assert!(app.connected);
        assert!(effects.iter().any(|effect| matches!(
            effect,
            crate::app::Effect::Discord(crate::app::Command::History { before: None, .. })
        )));
    }

    #[tokio::test]
    async fn runner_loss_without_a_stage_callback_disarms_until_ready() {
        let (gateway, mut rx) = gateway();
        gateway.shard_connected(ShardId(1), true).await;
        assert!(matches!(rx.try_recv(), Ok(Event::Connected(true))));
        gateway.shard_connected(ShardId(2), true).await;
        assert!(rx.try_recv().is_err());
        gateway.check_runners(&Mutex::default()).await;
        assert!(matches!(rx.try_recv(), Ok(Event::Connected(false))));
        gateway.shard_connected(ShardId(2), true).await;
        assert!(rx.try_recv().is_err());
        gateway.shard_connected(ShardId(1), true).await;
        assert!(matches!(rx.try_recv(), Ok(Event::Connected(true))));
    }

    #[tokio::test]
    async fn unrelated_shards_cannot_resume_an_interrupted_session() {
        let (gateway, mut rx) = gateway();
        gateway.shard_connected(ShardId(1), true).await;
        assert!(matches!(rx.try_recv(), Ok(Event::Connected(true))));
        gateway.shard_connected(ShardId(1), false).await;
        assert!(matches!(rx.try_recv(), Ok(Event::Connected(false))));
        gateway.shard_connected(ShardId(2), true).await;
        assert!(rx.try_recv().is_err());
        gateway.shard_connected(ShardId(2), false).await;
        gateway.shard_connected(ShardId(1), true).await;
        assert!(rx.try_recv().is_err());
        gateway.shard_connected(ShardId(2), true).await;
        assert!(matches!(rx.try_recv(), Ok(Event::Connected(true))));
    }
}
