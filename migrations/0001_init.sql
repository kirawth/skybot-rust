-- Discord's IDs are unsigned, but stay below 2^63 until the year 2084, so they fit into bigint.

create type case_kind as enum ('ban', 'unban', 'kick', 'timeout', 'untimeout', 'warn');

-- Hands out case numbers. Updating the row makes cases that are saved at once wait for each other.
create table case_counters (
    guild_id bigint primary key,
    last_number integer not null
);

create table cases (
    guild_id bigint not null,
    number integer not null,
    kind case_kind not null,
    target_id bigint not null,
    moderator_id bigint not null,
    reason text,
    created_at timestamptz not null default now(),
    expires_at timestamptz,
    -- Removed warnings keep their row, so that their number is never used again.
    removed_at timestamptz,
    primary key (guild_id, number)
);
create index cases_by_target on cases (guild_id, target_id, number desc);

create table temporary_bans (
    guild_id bigint not null,
    user_id bigint not null,
    case_number integer not null,
    expires_at timestamptz not null,
    primary key (guild_id, user_id)
);
create index temporary_bans_by_expiry on temporary_bans (expires_at);

create type log_topic as enum ('messages', 'members', 'server', 'moderation', 'tickets');

create table log_settings (
    guild_id bigint primary key,
    channel_id bigint not null,
    topics log_topic[] not null default enum_range(null::log_topic)
);

create table ticket_settings (
    guild_id bigint primary key,
    category_id bigint not null,
    staff_role_id bigint not null,
    transcript_channel_id bigint
);

create table tickets (
    id bigint generated always as identity primary key,
    guild_id bigint not null,
    opener_id bigint not null,
    -- Null while the channel is being created.
    channel_id bigint unique,
    subject text not null,
    claimed_by bigint,
    opened_at timestamptz not null default now(),
    closed_at timestamptz
);
create unique index tickets_one_open_per_member on tickets (guild_id, opener_id) where closed_at is null;

create table welcome_settings (
    guild_id bigint primary key,
    channel_id bigint not null,
    message text not null
);

create table autoroles (
    guild_id bigint not null,
    role_id bigint not null,
    primary key (guild_id, role_id)
);

-- Members who still have to pass membership screening before they get the autoroles.
create table pending_members (
    guild_id bigint not null,
    user_id bigint not null,
    primary key (guild_id, user_id)
);

create table afk (
    guild_id bigint not null,
    user_id bigint not null,
    status text not null,
    since timestamptz not null default now(),
    primary key (guild_id, user_id)
);

create table reminders (
    id bigint generated always as identity primary key,
    user_id bigint not null,
    channel_id bigint not null,
    text text not null,
    created_at timestamptz not null default now(),
    due_at timestamptz not null,
    -- Delivered reminders stay for a day, so that they can be snoozed.
    delivered_at timestamptz
);
create index reminders_by_due on reminders (due_at) where delivered_at is null;
create index reminders_by_user on reminders (user_id, due_at) where delivered_at is null;
