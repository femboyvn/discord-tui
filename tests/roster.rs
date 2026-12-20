use discord_tui::{
    app::{Action, AppEvent},
    mock,
    models::*,
};
use std::time::Instant;

#[test]
fn presence_burst_keeps_roster_complete_and_follows_selected_member_by_id() {
    let mut app = mock::demo();
    let gid = app.guild.unwrap();
    let first = 1_000u64;
    let n = 20_000u64;
    let people = (first..first + n)
        .map(|id| {
            let mut user = User::unnamed(UserId::new(id));
            user.name = format!("Member {:05}", id * 7919 % n);
            Member {
                user,
                roles: vec![RoleId::new(14)],
                timeout_until: None,
            }
        })
        .collect();
    app.observe(AppEvent::Members {
        guild: gid,
        members: people,
        presence: vec![],
        joined: false,
    });
    let selected = UserId::new(first + 17);
    app.dispatch(Action::Member(selected, false));
    app.dispatch(Action::Escape);
    let updates =
        (first..first + 64).map(|id| AppEvent::Presence(gid, UserId::new(id), Presence::Online));
    let now = Instant::now();
    app.observe_batch(updates);
    eprintln!("20k roster, 64 updates took {:?}", now.elapsed());
    let g = app.server().unwrap();
    assert_eq!(app.member_selected(), Some(selected));
    assert_eq!(
        g.roster
            .iter()
            .filter(|r| matches!(r, MemberRow::Person(_)))
            .count(),
        g.members.len()
    );
    assert_eq!(g.presence(selected), Presence::Online);
    assert!(
        g.roster
            .iter()
            .any(|r| matches!(r,MemberRow::Group(name,count) if name=="OFFLINE" && *count==19_944))
    );
}
