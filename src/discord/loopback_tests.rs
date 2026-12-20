//! Run separately where local sockets are permitted. All requests go to a
//! private loopback listener. No redirects, ambient proxies or credentials.
use super::requests::Rest;
use crate::{app::*, mock, models::*};
use serde_json::{Value, json, to_value};
use serenity::all as api;
use std::{sync::Arc, time::Duration};
use tokio::{
    io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader},
    net::TcpListener,
    time::timeout,
};

async fn exchange(
    cmd: Command,
    mut reply: impl FnMut(&str, &Value) -> Option<Value>,
) -> Option<AppEvent> {
    let listener = TcpListener::bind(("127.0.0.1", 0)).await.unwrap();
    let client = reqwest::Client::builder()
        .no_proxy()
        .redirect(reqwest::redirect::Policy::none())
        .build()
        .unwrap();
    let http = api::HttpBuilder::new("synthetic")
        .client(client)
        .proxy(format!("http://{}", listener.local_addr().unwrap()))
        .ratelimiter_disabled(true)
        .build();
    let rest = Rest {
        bot: mock::BOT,
        http: Arc::new(http),
        cache: Arc::new(api::Cache::default()),
    };
    let mut task = tokio::spawn(async move { rest.execute(cmd).await.ok().flatten() });
    timeout(Duration::from_secs(8),async {
        loop {
            let stream = tokio::select! {
                result = &mut task => return result.unwrap(),
                socket = listener.accept() => socket.unwrap().0,
            };
            let mut socket=BufReader::new(stream);
            let mut first=String::new();
            socket.read_line(&mut first).await.unwrap();
            let mut len=0;
            let mut authenticated=false;
            loop {
                let mut field=String::new();
                socket.read_line(&mut field).await.unwrap();
                if field.trim().is_empty(){break;}
                let (name,value)=field.split_once(':').unwrap();
                match name.to_lowercase().as_str() {
                    "content-length"=>len=value.trim().parse::<usize>().unwrap(),
                    "authorization"=>authenticated=value.trim()=="Bot synthetic",
                    _=>{}
                }
            }
            assert!(authenticated);
            let mut bytes=vec![0u8;len];
            socket.read_exact(&mut bytes).await.unwrap();
            let body=if bytes.is_empty(){Value::Null}else{serde_json::from_slice(&bytes).unwrap()};
            let request=first.split_once(" HTTP/").unwrap().0.replace("/api/v10","").replace("?&","?");
            let (status,body)=match reply(&request,&body) {
                Some(data)=>("200 OK",data.to_string()),
                None=>("204 No Content",String::new()),
            };
            socket.write_all(format!("HTTP/1.1 {status}\r\nConnection: close\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{body}",body.len()).as_bytes()).await.unwrap();
        }
    }).await.unwrap()
}

fn server(permitted: bool) -> api::Guild {
    let mut guild = api::Guild::default();
    guild.id = GuildId::new(1);
    guild.name = "Test server".into();
    guild.owner_id = UserId::new(1);
    for (id, position) in [(1, 0), (13, 3), (14, 1)] {
        let mut role = api::Role::default();
        role.id = RoleId::new(id);
        role.guild_id = guild.id;
        role.position = position;
        role.permissions = if permitted && id == 13 {
            Permissions::BAN_MEMBERS
        } else {
            Permissions::empty()
        };
        guild.roles.insert(role.id, role);
    }
    for (id, role) in [(mock::BOT, 13), (UserId::new(3), 14)] {
        let mut m = api::Member::default();
        m.user.id = id;
        m.user.bot = id == mock::BOT;
        m.user.name = format!("sample{id}");
        m.guild_id = guild.id;
        m.roles.push(RoleId::new(role));
        guild.members.insert(id, m);
    }
    guild
}

#[tokio::test]
#[ignore = "requires a loopback socket"]
async fn confirmed_ban_rechecks_permissions_and_preserves_message_history() {
    for permitted in [true, false] {
        let mut app = mock::demo();
        let target = Target {
            guild: app.guild,
            user: UserId::new(3),
            channel: None,
        };
        let request = Moderation {
            target,
            kind: ModerationKind::Ban,
        };
        assert!(app.dispatch(Action::Ask(request)).is_empty());
        assert!(app.dispatch(Action::Activate).is_empty());
        app.dispatch(Action::Ask(request));
        let Some(Effect::Discord(command)) = app.dispatch(Action::Confirm(true)).pop() else {
            panic!("ban never requested")
        };
        let g = server(permitted);
        let mut reads = 0;
        let mut writes = 0;
        let result = exchange(command, |request, _| {
            if request.starts_with("GET ") {
                reads += 1;
            }
            match request {
                "GET /guilds/1" => Some(to_value(&g).unwrap()),
                "GET /guilds/1/members/10" => Some(to_value(&g.members[&mock::BOT]).unwrap()),
                "GET /guilds/1/members/3" => Some(to_value(&g.members[&target.user]).unwrap()),
                "PUT /guilds/1/bans/3?delete_message_seconds=0" if permitted => {
                    assert_eq!(reads, 3);
                    writes += 1;
                    None
                }
                _ => panic!("unexpected synthetic request {request}"),
            }
        })
        .await;
        assert_eq!(reads, 3);
        assert_eq!(writes, usize::from(permitted));
        assert_eq!(
            matches!(result,Some(AppEvent::Moderated(req)) if req==request),
            permitted
        );
    }
}

#[tokio::test]
#[ignore = "requires a loopback socket"]
async fn verified_dm_reply_routes_to_the_selected_message_without_mass_mentions() {
    let channel = ChannelId::new(900);
    let mut author = api::User::default();
    author.id = UserId::new(3);
    author.name = "Synthetic".into();
    let mut reply = api::Message::default();
    reply.id = MessageId::new(501);
    reply.author.id = mock::BOT;
    reply.channel_id = channel;
    reply.content = "Synthetic reply".into();
    let command = Command::Send {
        request: 42,
        channel,
        draft: Draft {
            text: reply.content.clone(),
            reply: Some(MessageId::new(500)),
            ..Default::default()
        },
        allow_mass_mentions: false,
    };
    let result = exchange(command, |request, body| match request {
        "GET /channels/900" => Some(json!({"id":"900","type":1,"recipients":[author]})),
        "POST /channels/900/messages" => {
            assert_eq!(body["message_reference"]["message_id"], "500");
            assert_eq!(body["message_reference"]["channel_id"], "900");
            assert_eq!(body["allowed_mentions"]["parse"], json!(["users"]));
            assert_eq!(body["allowed_mentions"]["replied_user"], false);
            Some(to_value(&reply).unwrap())
        }
        _ => panic!("unexpected synthetic request {request}"),
    })
    .await;
    assert!(matches!(result,Some(AppEvent::Sent(42,m)) if m.id==reply.id && m.channel==channel));
}
