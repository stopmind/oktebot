use crate::{
    bot::{
        auth::*,
        index::*,
        oknounit::*,
        profile::*,
        router::{HandlerOptions, PrivilegeLevel, Router},
        session::SessionState,
        submissions::*,
        support::*,
        *,
    },
    states, w,
};

pub const CANCEL_CALLBACK: &str = "cancel";
pub const HELP_CALLBACK: &str = "help";
pub const BIO_CALLBACK: &str = "bio";
pub const PROFILE_CALLBACK_PREFIX: &str = "profile";
pub const SUPPORT_SELECTED_CALLBACK_PREFIX: &str = "support-selected";
pub const UNIT_JOIN_CALLBACK: &str = "unit-join";
pub const UNIT_REPORT_CALLBACK_PREFIX: &str = "unit-feedback";
pub const UNIT_ACCEPT_FEEDBACK_CALLBACK_PREFIX: &str = "unit-accept";
pub const DROPS_HISTORY_CALLBACK: &str = "drops-history:0";
pub const DROPS_HISTORY_CALLBACK_PREFIX: &str = "drops-history";
pub const MENU_CALLBACK: &str = "menu";
pub const SUPPORT_CALLBACK: &str = "support";
pub const ME_CALLBACK: &str = "me";
pub const UNIT_INFO_CALLBACK: &str = "unit-info";
pub const TOP_CALLBACK_PREFIX: &str = "top";
pub const TOP_CALLBACK: &str = "top:0";
pub const INDEX_CALLBACK: &str = "index";
pub const INDEX_HELP_CALLBACK: &str = "index-help";
pub const REG_CALLBACK: &str = "register";
pub const UNIT_REG_CALLBACK: &str = "unit-register";

#[rustfmt::skip]
pub fn scheme() -> Router {
    let mut router = Router::default();

    router
        .state(states! {
            SessionState::WaitUnitReport { drop_id } => on_unit_report_message([user], drop_id),
            SessionState::WaitBioMessage => on_bio_message([user]),
            SessionState::WaitSupportMessage { category } => on_support_message([user], category),
            SessionState::WaitIndexUrl => on_index_url_message([user]),
            SessionState::WaitNotificationBody { title } => on_notify_body([user], title),
            SessionState::WaitNotificationTargets { title, body } => on_notify_targets([user], title, body)
        })
        .command("start", w!(on_main_menu_command), HandlerOptions::empty()
            .only_private(true))
        .command("menu", w!(on_main_menu_command), HandlerOptions::empty()
            .only_private(true))
        .command("support", w!(on_support_command), HandlerOptions::empty()
            .only_private(true)
            .check_blacklist(true))
        .command("bio", w!(on_bio_command), HandlerOptions::empty()
            .only_private(true))
        .command("help", w!(on_help_command), HandlerOptions::empty())
        .command("info", w!(on_info_command), HandlerOptions::empty())
        .command("me", w!(on_me_command), HandlerOptions::empty())
        .command("add_admin", w!(on_add_admin_command), HandlerOptions::empty()
            .required_privilege(PrivilegeLevel::SuperAdmin))
        .command("del_admin", w!(on_del_admin), HandlerOptions::empty()
            .required_privilege(PrivilegeLevel::SuperAdmin))
        .command("rep", w!(on_change_rep), HandlerOptions::empty()
            .required_privilege(PrivilegeLevel::Admin))
        .command("top", w!(on_top_command), HandlerOptions::empty())
        .command("unit", w!(on_unit_info_command), HandlerOptions::empty())
        .command("feedback", w!(on_unit_report_command), HandlerOptions::empty()
            .only_private(true)
            .check_blacklist(true))
        .command("drop", w!(on_drop_command), HandlerOptions::empty()
            .required_privilege(PrivilegeLevel::SuperAdmin))
        .command("ban", w!(on_ban_command), HandlerOptions::empty()
            .required_privilege(PrivilegeLevel::Admin))
        .command("unban", w!(on_unban_command), HandlerOptions::empty()
            .required_privilege(PrivilegeLevel::Admin))
        .command("index", w!(on_index_command), HandlerOptions::empty())
        .command("auth", w!(on_auth_command), HandlerOptions::empty()
            .only_private(true))
        .command("deact", w!(on_deactivate_command), HandlerOptions::empty())
        .command("reg", w!(on_reg_command), HandlerOptions::empty()
            .only_private(true))
        .command("forget", w!(on_forget_command), HandlerOptions::empty()
            .only_private(true))
        .command("add_mod", w!(on_add_moderator_command), HandlerOptions::empty()
            .required_privilege(PrivilegeLevel::SuperAdmin))
        .command("del_mod", w!(on_del_moderator_command), HandlerOptions::empty()
            .required_privilege(PrivilegeLevel::SuperAdmin))
        .command("notify", w!(on_notify_command), HandlerOptions::empty()
            .required_privilege(PrivilegeLevel::SuperAdmin))
        .command("random", w!(on_random_command), HandlerOptions::empty())
        .command("itch", w!(on_itch_command), HandlerOptions::empty())
        .command("youtube", w!(on_youtube_command), HandlerOptions::empty())
        .command("telegram", w!(on_telegram_command), HandlerOptions::empty())
        .command("soundcloud", w!(on_soundcloud_command), HandlerOptions::empty())
        .command("bandcamp", w!(on_bandcamp_command), HandlerOptions::empty())
        .command("github", w!(on_github_command), HandlerOptions::empty())
        .command("boosty", w!(on_boosty_command), HandlerOptions::empty())
        .command("respect", w!(on_respect_command), HandlerOptions::empty())
        .command("disrespect", w!(on_disrespect_command), HandlerOptions::empty())

        .callback(CANCEL_CALLBACK, w!(on_cancel_callback), HandlerOptions::empty())
        .callback(HELP_CALLBACK, w!(on_help_callback), HandlerOptions::empty())
        .callback(BIO_CALLBACK, w!(on_bio_callback), HandlerOptions::empty()
            .only_private(true))
        .callback(MENU_CALLBACK, w!(on_main_menu_callback),HandlerOptions::empty()
            .only_private(true)
            .remove_old_message(true))
        .callback(UNIT_INFO_CALLBACK, w!(on_unit_info_callback), HandlerOptions::empty()
            .remove_old_message(true))
        .callback(ME_CALLBACK, w!(on_me_callback), HandlerOptions::empty()
            .remove_old_message(true))
        .callback(SUPPORT_CALLBACK, w!(on_support_callback), HandlerOptions::empty()
            .only_private(true)
            .check_blacklist(true)
            .remove_old_message(true))
        .callback(UNIT_JOIN_CALLBACK, w!(on_unit_join_callback), HandlerOptions::empty())
        .callback(DROPS_HISTORY_CALLBACK_PREFIX, w!(on_drops_history_callback), HandlerOptions::empty()
            .remove_old_message(true))
        .callback(PROFILE_CALLBACK_PREFIX, w!(on_profile_callback), HandlerOptions::empty())
        .callback(SUPPORT_SELECTED_CALLBACK_PREFIX, w!(on_support_selected_callback), HandlerOptions::empty()
            .only_private(true)
            .check_blacklist(true))
        .callback(UNIT_REPORT_CALLBACK_PREFIX, w!(on_unit_report_callback), HandlerOptions::empty()
            .only_private(true)
            .check_blacklist(true))
        .callback(UNIT_ACCEPT_FEEDBACK_CALLBACK_PREFIX, w!(on_unit_accept_report_callback), HandlerOptions::empty()
            .required_privilege(PrivilegeLevel::Admin))
        .callback(TOP_CALLBACK_PREFIX, w!(on_top_callback), HandlerOptions::empty()
            .remove_old_message(true))
        .callback(INDEX_CALLBACK, w!(on_index_callback), HandlerOptions::empty()
            .remove_old_message(true))
        .callback(INDEX_HELP_CALLBACK, w!(on_index_help_callback), HandlerOptions::empty()
            .remove_old_message(true))
        .callback(REG_CALLBACK, w!(on_reg_callback), HandlerOptions::empty()
            .only_private(true)
            .remove_old_message(true))
        .callback(UNIT_REG_CALLBACK, w!(on_unit_reg_callback), HandlerOptions::empty()
            .only_private(true)
            .remove_old_message(true));

    router
}
