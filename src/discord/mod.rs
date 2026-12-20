mod client;
pub use client::DiscordService;
pub mod convert;
mod gateway;
mod messages;
mod moderation;
pub mod permissions;
mod requests;
use serenity::all::GatewayIntents;

pub fn intents() -> GatewayIntents {
    use GatewayIntents as I;
    I::GUILDS
        | I::GUILD_MESSAGES
        | I::DIRECT_MESSAGES
        | I::MESSAGE_CONTENT
        | I::GUILD_MEMBERS
        | I::GUILD_PRESENCES
        | I::GUILD_VOICE_STATES
        | I::GUILD_MESSAGE_REACTIONS
        | I::DIRECT_MESSAGE_REACTIONS
        | I::GUILD_MESSAGE_TYPING
        | I::DIRECT_MESSAGE_TYPING
}

#[cfg(test)]
mod loopback_tests;
