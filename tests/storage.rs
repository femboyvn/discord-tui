use discord_tui::{
    app::*,
    config::Config,
    mock,
    models::*,
    storage::{DmIds, StorageCommand as Op, StorageService},
};
use std::fs;
use tokio::sync::mpsc;

fn ids(ch: u64, who: u64) -> DmIds {
    DmIds {
        channel_id: ChannelId::new(ch),
        recipient_id: UserId::new(who),
    }
}

#[tokio::test]
async fn restart_preserves_only_ids_and_forget_is_account_scoped() {
    let dir = tempfile::tempdir().unwrap();
    let (events, mut updates) = mpsc::channel(8);
    let me = UserId::new(10);
    let second = UserId::new(20);
    let service = StorageService::spawn(Some(dir.path().to_path_buf()), None, events.clone());
    service.submit(Op::Remember(me, ids(40, 50)));
    service.submit(Op::Remember(me, ids(40, 50)));
    service.submit(Op::Remember(second, ids(41, 51)));
    service.shutdown().await;
    let path = dir.path().join("accounts/10/dm-index.json");
    let json: serde_json::Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
    assert_eq!(
        json,
        serde_json::json!([{"channel_id":"40","recipient_id":"50"}])
    );
    let service = StorageService::spawn(Some(dir.path().to_path_buf()), None, events);
    service.submit(Op::Load(me));
    assert!(
        matches!(updates.recv().await,Some(AppEvent::Remembered(bot,records)) if bot==me && records==vec![ids(40,50)])
    );
    service.submit(Op::Forget(me, ChannelId::new(40)));
    service.submit(Op::Load(me));
    service.submit(Op::Load(second));
    service.shutdown().await;
    assert!(
        matches!(updates.recv().await,Some(AppEvent::Remembered(bot,records)) if bot==me && records.is_empty())
    );
    assert!(
        matches!(updates.recv().await,Some(AppEvent::Remembered(bot,records)) if bot==second && records==vec![ids(41,51)])
    );
}

#[test]
fn demo_and_disabled_sessions_never_request_dm_io() {
    for demo in [false, true] {
        let mut app = AppState::new(Config::default());
        app.demo = demo;
        app.config.storage.remember_dm_ids = demo;
        let me = mock::demo().me.unwrap();
        let dm = Room::dm(ChannelId::new(40), &User::unnamed(UserId::new(50)));
        assert!(app.observe(AppEvent::Authenticated(me)).is_empty());
        assert!(app.observe(AppEvent::Discovered(dm)).is_empty());
        app.dispatch(Action::Open(ChannelId::new(40)));
        assert!(app.dispatch(Action::Forget).is_empty());
        app.observe(AppEvent::Remembered(mock::BOT, vec![ids(40, 50)]));
        assert!(app.rooms.is_empty());
    }
}

#[test]
fn only_authenticated_bot_gets_its_index_and_late_lookup_cannot_undo_forget() {
    let mut app = AppState::new(Config::default());
    let me = mock::demo().me.unwrap();
    assert!(
        matches!(app.observe(AppEvent::Authenticated(me)).as_slice(),[Effect::Storage(Op::Load(id))] if *id==mock::BOT)
    );
    app.observe(AppEvent::Remembered(UserId::new(300), vec![ids(40, 50)]));
    assert!(app.rooms.is_empty());
    app.observe(AppEvent::Remembered(mock::BOT, vec![ids(40, 50)]));
    let ch = ChannelId::new(40);
    assert!(matches!(
        app.dispatch(Action::Open(ch)).as_slice(),
        [Effect::Discord(Command::ResolveDm(_))]
    ));
    assert!(!app.room().unwrap().writable());
    assert!(
        matches!(app.dispatch(Action::Forget).as_slice(),[Effect::Storage(Op::Forget(bot,channel))] if *bot==mock::BOT && *channel==ch)
    );
    app.observe(AppEvent::VerifiedDm(Room::dm(
        ch,
        &User::unnamed(UserId::new(50)),
    )));
    assert!(app.rooms.is_empty());
    let changes = app.observe(AppEvent::Discovered(Room::dm(
        ch,
        &User::unnamed(UserId::new(50)),
    )));
    assert!(
        matches!(changes.as_slice(),[Effect::Storage(Op::Remember(bot,dm))] if *bot==mock::BOT && *dm==ids(40,50))
    );
}

#[tokio::test]
async fn malformed_index_is_reported_and_never_overwritten() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("accounts/10/dm-index.json");
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(&path, "invalid").unwrap();
    let (events, mut updates) = mpsc::channel(4);
    let service = StorageService::spawn(Some(dir.path().to_path_buf()), None, events);
    service.submit(Op::Remember(mock::BOT, ids(40, 50)));
    service.shutdown().await;
    assert!(matches!(updates.recv().await, Some(AppEvent::Notice(_))));
    assert_eq!(fs::read_to_string(path).unwrap(), "invalid");
}
