// ! The recipes of the services: DATA, not code.
//!
// ! WHY DATA
//! ---------
// ! MEASURED (2026-12-04): every service has its own web and its own way of
// ! logging in, of listing the conversations and of sending a message.  If
// ! the recipes were code, every new service would be a new branch of a
//! `match` and the daemon would grow a hundred of them.  Here they are a
// ! TABLE: the daemon runs the steps of the table, and the table is the only one
// ! thing that changes when a service changes its DOM.
//!
// ! WHAT IS VERIFIED AND WHAT IS NOT
//! --------------------------------
// ! * The ENDPOINTS come from the research of the native interface
//!   (`/workspace/scratch/research/nativo`): they are documented and, for
// !   ChatGPT, Claude, DeepSeek and Kimi, they are ALREADY USED by the
//!   daemon (`sync_web.rs`).  The ones that the research marked as
// !   NOT VERIFIED are marked as NOT VERIFIED here too.
// ! * The SELECTORS are NOT VERIFIED: nobody has run them against the real
// !   pages.  They are the best guess from the DOM that each service is
// !   known to use, and the first run against the real page is what will
//!   confirm (or correct) them.  Every recipe says `verified: false`.
//!
// ! THE LOGIN
//! ---------
// ! The owner has an account of every Google email in Gemini, MiniMax, Grok,
// ! ChatGPT, Kimi, Claude and Manus.  The login with Google is the same
// ! everywhere, so it is ONE table that the recipes share: EVERY service
// ! of the owner (Claude, ChatGPT, Gemini, Grok, DeepSeek, Kimi, MiniMax and
// ! Manus) offers Google.
//!
// ! THE PASSWORD
//! -------------
// ! The daemon NEVER types a password.  The step of the password is
//! `Action::Human`: the recipe stops there and says so.  Nothing is typed
// ! and nothing is stolen: the human does that part on the screen of the
//! phone.

// / What a step of a recipe does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    // /Open a page.
    Navigate,
    // / Click an element.
    Click,
    /// Write in an element.
    Type,
    // /Wait until an element is there.
    WaitFor,
    // / Read a value out of the page.
    Read,
    // / Press a key (the key is in the value of the step).
    PressKey,
    // / The HUMAN has to do this one (a password, a challenge, a consent).
    Human,
}

// / One step of a recipe.
#[derive(Clone, Copy, Debug)]
pub struct Step {
    // / What the step does.
    pub action: Action,
    // / The CSS selector of the element (empty when the text is enough).
    pub selector: &'static str,
    // / The value of the step: the URL, the text to write, the text of the
    // / element or the key.
    pub value: &'static str,
    // / What the step is for.
    pub note: &'static str,
}

// / The macro that writes a step without repeating the names of the fields.
macro_rules! step {
    ($action:expr, $selector:expr, $value:expr, $note:expr) => {
        Step {
            action: $action,
            selector: $selector,
            value: $value,
            note: $note,
        }
    };
}

// / The endpoints that the research measured.
#[derive(Clone, Copy, Debug)]
pub struct Endpoints {
    // / The list of the conversations.
    pub list: &'static str,
    // / The reading of a conversation.
    pub read: &'static str,
    // / The sending of a message.
    pub send: &'static str,
    /// `true` when the endpoints are the ones that the daemon already uses.
    pub verified: bool,
}

// / The recipe of a service.
#[derive(Clone, Copy, Debug)]
pub struct Recipe {
    /// The name of the service (`chatgpt`, `claude`, ...).
    pub service: &'static str,
    // / The name that the human sees.
    pub label: &'static str,
    // / The web of the service.
    pub web_url: &'static str,
    // / The endpoints of the service (the reference of what the web does).
    pub endpoints: Endpoints,
    /// The provider of the identity (`google`, ...).
    pub login_provider: &'static str,
    // /Where the login starts.
    pub login_start: &'static str,
    // / The steps of the login.
    pub login_steps: &'static [Step],
    // / The steps to list the conversations.
    pub list: &'static [Step],
    // / The steps to read a conversation.
    pub read: &'static [Step],
    // / The steps to send a message.
    pub send: &'static [Step],
    // / The steps to open the settings.
    pub settings: &'static [Step],
    /// `true` when the steps have run against the real page.
    pub verified: bool,
    // / Why they have not.
    pub note: &'static str,
}

// / The steps of the login with Google.
///
// / They are the same for every service that accepts the Google account of
// / the owner: Gemini, MiniMax, Grok, ChatGPT, Kimi, Claude and Manus.
pub const GOOGLE_STEPS: &[Step] = &[
    step!(
        Action::Click,
        "",
        "Log in",
        "the button that opens the login of the service"
    ),
    step!(
        Action::Click,
        "",
        "Continue with Google",
        "the button of Google inside the login of the service"
    ),
    step!(
        Action::WaitFor,
        "input[type='email']",
        "",
        "the account of Google asks for the email"
    ),
    step!(
        Action::Type,
        "input[type='email']",
        "{email}",
        "the email of the owner"
    ),
    step!(
        Action::PressKey,
        "input[type='email']",
        "Enter",
        "the next of Google"
    ),
    step!(
        Action::WaitFor,
        "input[type='password']",
        "",
        "the account of Google asks for the password"
    ),
    step!(
        Action::Human,
        "",
        "",
        "THE PASSWORD AND THE SECOND FACTOR ARE TYPED BY THE HUMAN: the daemon never types a password"
    ),
    step!(
        Action::WaitFor,
        "",
        "Continue",
        "the consent of Google, when it asks for it"
    ),
    step!(
        Action::Human,
        "",
        "",
        "the consent is given by the human"
    ),
];

// / The steps of the login with the email (when there is no Google button).
///
// / NONE of the eight services of the owner uses it today: all eight offer
// / Google.  It stays on the table for the services that sign in with an
// / email, and its steps are checked by the tests like the ones from Google.
pub const EMAIL_STEPS: &[Step] = &[
    step!(
        Action::Click,
        "",
        "Log in",
        "the button that opens the login of the service"
    ),
    step!(
        Action::WaitFor,
        "input[type='email']",
        "",
        "the login asks for the email"
    ),
    step!(
        Action::Type,
        "input[type='email']",
        "{email}",
        "the email of the owner"
    ),
    step!(
        Action::PressKey,
        "input[type='email']",
        "Enter",
        "the next"
    ),
    step!(
        Action::Human,
        "",
        "",
        "THE PASSWORD AND THE SECOND FACTOR ARE TYPED BY THE HUMAN: the daemon never types a password"
    ),
];

// / The recipes of every service.
pub const RECIPES: &[Recipe] = &[
    Recipe {
        service: "chatgpt",
        label: "ChatGPT",
        web_url: "https://chatgpt.com/",
        endpoints: Endpoints {
            list: "GET https://chatgpt.com/backend-api/conversations?offset=0&limit=100",
            read: "GET https://chatgpt.com/backend-api/conversation/{id}",
            send: "POST https://chatgpt.com/backend-api/f/conversation (SSE with patches {p,o,v,c}); NOT VERIFIED which of /backend-api/conversation and /backend-api/f/conversation the app uses today, and the web needs the whole Sentinel cycle (proof of work + Turnstile)",
            verified: true,
        },
        login_provider: "google",
        login_start: "https://chatgpt.com/auth/login",
        login_steps: GOOGLE_STEPS,
        list: &[
            step!(
                Action::WaitFor,
                "nav",
                "",
                "the sidebar of the conversations"
            ),
            step!(
                Action::Read,
                "a[href^='/c/']",
                "href",
                "the link of every conversation of the sidebar"
            ),
        ],
        read: &[
            step!(
                Action::Navigate,
                "",
                "https://chatgpt.com/c/{id}",
                "the conversation"
            ),
            step!(
                Action::WaitFor,
                "main",
                "",
                "the page of the conversation"
            ),
            step!(
                Action::Read,
                "[data-message-author-role]",
                "text",
                "every message of the thread, with its author"
            ),
        ],
        send: &[
            step!(
                Action::WaitFor,
                "textarea#prompt-textarea",
                "",
                "the box of the message"
            ),
            step!(
                Action::Type,
                "textarea#prompt-textarea",
                "{text}",
                "the message"
            ),
            step!(
                Action::Click,
                "button[data-testid='send-button']",
                "",
                "the button that sends (NOT VERIFIED: in the web the ENTER also sends)"
            ),
            step!(
                Action::WaitFor,
                "[data-message-author-role='assistant']",
                "",
                "the answer arrives"
            ),
        ],
        settings: &[
            step!(
                Action::Navigate,
                "",
                "https://chatgpt.com/#settings/General",
                "the settings of the account"
            ),
            step!(
                Action::Read,
                "main",
                "text",
                "the settings, read as text"
            ),
        ],
        verified: false,
        note: "The endpoints are the ones the daemon ALREADY uses (sync_web.rs, pull_service). The SELECTORS are NOT VERIFIED: nobody has run them against the real page.",
    },
    Recipe {
        service: "claude",
        label: "Claude",
        web_url: "https://claude.ai/new",
        endpoints: Endpoints {
            list: "GET https://claude.ai/api/organizations/{org}/chat_conversations?limit=100",
            read: "GET https://claude.ai/api/organizations/{org}/chat_conversations/{id}?rendering_mode=raw",
            send: "POST https://claude.ai/api/organizations/{org}/chat_conversations/{id}/completion (SSE with ten kinds of event)",
            verified: true,
        },
        login_provider: "google",
        login_start: "https://claude.ai/auth/login",
        login_steps: GOOGLE_STEPS,
        list: &[
            step!(
                Action::WaitFor,
                "nav",
                "",
                "the sidebar of the conversations"
            ),
            step!(
                Action::Read,
                "a[href^='/chat/']",
                "href",
                "the link of every conversation of the sidebar"
            ),
        ],
        read: &[
            step!(
                Action::Navigate,
                "",
                "https://claude.ai/chat/{id}",
                "the conversation"
            ),
            step!(
                Action::WaitFor,
                "main",
                "",
                "the page of the conversation"
            ),
            step!(
                Action::Read,
                "div[data-testid='chat-message']",
                "text",
                "every message of the thread"
            ),
        ],
        send: &[
            step!(
                Action::WaitFor,
                "div[contenteditable='true']",
                "",
                "the box of the message"
            ),
            step!(
                Action::Type,
                "div[contenteditable='true']",
                "{text}",
                "the message"
            ),
            step!(
                Action::PressKey,
                "div[contenteditable='true']",
                "Enter",
                "the ENTER sends the message"
            ),
            step!(
                Action::WaitFor,
                "div[data-testid='chat-message']",
                "",
                "the answer arrives"
            ),
        ],
        settings: &[
            step!(
                Action::Navigate,
                "",
                "https://claude.ai/settings/profile",
                "the profile of the account"
            ),
            step!(
                Action::Read,
                "main",
                "text",
                "the settings, read as text"
            ),
        ],
        verified: false,
        note: "The endpoints are the ones the daemon ALREADY uses (sync_web.rs, pull_service). The SELECTORS are NOT VERIFIED.",
    },
    Recipe {
        service: "gemini",
        label: "Gemini",
        web_url: "https://gemini.google.com/app",
        endpoints: Endpoints {
            list: "POST https://gemini.google.com/_/BardChatUi/data/batchexecute with the rpcid MaZiqc (NOT VERIFIED: the repo uses /app/api/rpc and the ids of the rpc change with every deploy)",
            read: "the same with the rpcid hNvQHb (NOT VERIFIED: the id changes with every deploy)",
            send: "NOT VERIFIED: the rpc of the generation (StreamGenerate) is not documented",
            verified: false,
        },
        login_provider: "google",
        login_start: "https://gemini.google.com/app",
        login_steps: GOOGLE_STEPS,
        list: &[
            step!(
                Action::WaitFor,
                "nav",
                "",
                "the sidebar of the conversations"
            ),
            step!(
                Action::Read,
                "a[href*='/app/']",
                "href",
                "the link of every conversation of the sidebar"
            ),
        ],
        read: &[
            step!(
                Action::Navigate,
                "",
                "https://gemini.google.com/app/{id}",
                "the conversation"
            ),
            step!(
                Action::WaitFor,
                "main",
                "",
                "the page of the conversation"
            ),
            step!(
                Action::Read,
                "message-content",
                "text",
                "every message of the thread"
            ),
        ],
        send: &[
            step!(
                Action::WaitFor,
                "rich-textarea .ql-editor",
                "",
                "the box of the message"
            ),
            step!(
                Action::Type,
                "rich-textarea .ql-editor",
                "{text}",
                "the message"
            ),
            step!(
                Action::PressKey,
                "rich-textarea .ql-editor",
                "Enter",
                "the ENTER sends the message"
            ),
            step!(
                Action::WaitFor,
                "message-content",
                "",
                "the answer arrives"
            ),
        ],
        settings: &[
            step!(
                Action::Navigate,
                "",
                "https://gemini.google.com/app/settings",
                "the settings of the account"
            ),
            step!(
                Action::Read,
                "main",
                "text",
                "the settings, read as text"
            ),
        ],
        verified: false,
        note: "The research could not verify which endpoint the app uses today and the ids of the rpc change with every deploy. The SELECTORS are NOT VERIFIED.",
    },
    Recipe {
        service: "deepseek",
        label: "DeepSeek",
        web_url: "https://chat.deepseek.com/",
        endpoints: Endpoints {
            list: "GET https://chat.deepseek.com/api/v0/chat_session_list",
            read: "GET https://chat.deepseek.com/api/v0/chat_session?chat_session_id={id}",
            send: "POST https://chat.deepseek.com/api/v0/chat/completion (needs the proof of work in the header x-ds-pow-response)",
            verified: true,
        },
        login_provider: "google",
        login_start: "https://chat.deepseek.com/sign_in",
        login_steps: GOOGLE_STEPS,
        list: &[
            step!(
                Action::WaitFor,
                "nav",
                "",
                "the sidebar of the conversations"
            ),
            step!(
                Action::Read,
                "a[href*='/a/chat/s/']",
                "href",
                "the link of every conversation of the sidebar"
            ),
        ],
        read: &[
            step!(
                Action::Navigate,
                "",
                "https://chat.deepseek.com/a/chat/s/{id}",
                "the conversation"
            ),
            step!(
                Action::WaitFor,
                "main",
                "",
                "the page of the conversation"
            ),
            step!(
                Action::Read,
                "[class*='fbb737a4']",
                "text",
                "every message of the thread"
            ),
        ],
        send: &[
            step!(
                Action::WaitFor,
                "textarea#fake-input",
                "",
                "the box of the message"
            ),
            step!(
                Action::Type,
                "textarea#fake-input",
                "{text}",
                "the message"
            ),
            step!(
                Action::PressKey,
                "textarea#fake-input",
                "Enter",
                "the ENTER sends the message"
            ),
        ],
        settings: &[],
        verified: false,
        note: "The endpoints are the ones the daemon ALREADY uses (sync_web.rs, pull_service). The proof of work is NOT solved by the browser: it is a barrier of the API, not of the page. The SELECTORS are NOT VERIFIED.",
    },
    Recipe {
        service: "grok",
        label: "Grok",
        web_url: "https://grok.com/",
        endpoints: Endpoints {
            list: "GET https://grok.com/rest/app-chat/conversations?pageSize=60",
            read: "GET https://grok.com/rest/app-chat/conversations/{id}/response-node and POST https://grok.com/rest/app-chat/conversations/{id}/load-responses",
            send: "NOT VERIFIED: no source documents the endpoint that sends a message in grok.com",
            verified: false,
        },
        login_provider: "google",
        login_start: "https://grok.com/",
        login_steps: GOOGLE_STEPS,
        list: &[
            step!(
                Action::WaitFor,
                "nav",
                "",
                "the sidebar of the conversations"
            ),
            step!(
                Action::Read,
                "a[href*='/c/']",
                "href",
                "the link of every conversation of the sidebar"
            ),
        ],
        read: &[
            step!(
                Action::Navigate,
                "",
                "https://grok.com/c/{id}",
                "the conversation"
            ),
            step!(
                Action::WaitFor,
                "main",
                "",
                "the page of the conversation"
            ),
            step!(
                Action::Read,
                "[class*='response-text']",
                "text",
                "every message of the thread"
            ),
        ],
        send: &[
            step!(
                Action::WaitFor,
                "textarea",
                "",
                "the box of the message"
            ),
            step!(
                Action::Type,
                "textarea",
                "{text}",
                "the message"
            ),
            step!(
                Action::PressKey,
                "textarea",
                "Enter",
                "the ENTER sends the message"
            ),
        ],
        settings: &[
            step!(
                Action::Navigate,
                "",
                "https://grok.com/settings",
                "the settings of the account"
            ),
            step!(
                Action::Read,
                "main",
                "text",
                "the settings, read as text"
            ),
        ],
        verified: false,
        note: "The reading of Grok is the cleanest of the inventory (plain JSON REST with the cookies) but the research could not verify the endpoint of the send. The SELECTORS are NOT VERIFIED.",
    },
    Recipe {
        service: "kimi",
        label: "Kimi",
        web_url: "https://www.kimi.com/",
        endpoints: Endpoints {
            list: "GET https://www.kimi.com/api/chat/list",
            read: "GET https://www.kimi.com/api/chat/{id}",
            send: "POST https://www.kimi.com/apiv2/kimi.gateway.chat.v1.ChatService/Chat (Connect-RPC: 0x00 + length of 4 bytes + JSON)",
            verified: true,
        },
        login_provider: "google",
        login_start: "https://www.kimi.com/",
        login_steps: GOOGLE_STEPS,
        list: &[
            step!(
                Action::WaitFor,
                "nav",
                "",
                "the sidebar of the conversations"
            ),
            step!(
                Action::Read,
                "a[href*='/chat/']",
                "href",
                "the link of every conversation of the sidebar"
            ),
        ],
        read: &[
            step!(
                Action::Navigate,
                "",
                "https://www.kimi.com/chat/{id}",
                "the conversation"
            ),
            step!(
                Action::WaitFor,
                "main",
                "",
                "the page of the conversation"
            ),
            step!(
                Action::Read,
                "[class*='chat-message']",
                "text",
                "every message of the thread"
            ),
        ],
        send: &[
            step!(
                Action::WaitFor,
                "div[contenteditable='true']",
                "",
                "the box of the message"
            ),
            step!(
                Action::Type,
                "div[contenteditable='true']",
                "{text}",
                "the message"
            ),
            step!(
                Action::PressKey,
                "div[contenteditable='true']",
                "Enter",
                "the ENTER sends the message"
            ),
        ],
        settings: &[
            step!(
                Action::Navigate,
                "",
                "https://www.kimi.com/settings",
                "the settings of the account"
            ),
            step!(
                Action::Read,
                "main",
                "text",
                "the settings, read as text"
            ),
        ],
        verified: false,
        note: "The endpoints of the reading are the ones the daemon ALREADY uses (sync_web.rs, pull_service); the sending is Connect-RPC and the keys of its body are NOT VERIFIED. The SELECTORS are NOT VERIFIED.",
    },
    Recipe {
        service: "minimax",
        label: "MiniMax",
        web_url: "https://www.minimax.io/chat",
        endpoints: Endpoints {
            list: "NOT VERIFIED: the research found no endpoint that lists the conversations of agent.minimax.io",
            read: "NOT VERIFIED: same reason",
            send: "NOT VERIFIED: the private surface signs every request with a double md5 (x-signature and yy) and the literal of the salt was never extracted",
            verified: false,
        },
        login_provider: "google",
        login_start: "https://www.minimax.io/",
        login_steps: GOOGLE_STEPS,
        list: &[
            step!(
                Action::WaitFor,
                "nav",
                "",
                "the sidebar of the conversations"
            ),
            step!(
                Action::Read,
                "a[href*='/chat/']",
                "href",
                "the link of every conversation of the sidebar"
            ),
        ],
        read: &[
            step!(
                Action::Navigate,
                "",
                "https://www.minimax.io/chat/{id}",
                "the conversation"
            ),
            step!(
                Action::WaitFor,
                "main",
                "",
                "the page of the conversation"
            ),
            step!(
                Action::Read,
                "[class*='message']",
                "text",
                "every message of the thread"
            ),
        ],
        send: &[
            step!(
                Action::WaitFor,
                "textarea",
                "",
                "the box of the message"
            ),
            step!(
                Action::Type,
                "textarea",
                "{text}",
                "the message"
            ),
            step!(
                Action::PressKey,
                "textarea",
                "Enter",
                "the ENTER sends the message"
            ),
        ],
        settings: &[
            step!(
                Action::Navigate,
                "",
                "https://www.minimax.io/settings",
                "the settings of the account"
            ),
            step!(
                Action::Read,
                "main",
                "text",
                "the settings, read as text"
            ),
        ],
        verified: false,
        note: "MiniMax is the worst case of the inventory: the api of the platform is already in the vault of providers but the web needs a double signature that nobody has extracted. The SELECTORS are NOT VERIFIED.",
    },
    Recipe {
        service: "manus",
        label: "Manus",
        web_url: "https://manus.im/",
        endpoints: Endpoints {
            list: "NOT VERIFIED: the research did not cover Manus",
            read: "NOT VERIFIED: same reason",
            send: "NOT VERIFIED: same reason",
            verified: false,
        },
        login_provider: "google",
        login_start: "https://manus.im/",
        login_steps: GOOGLE_STEPS,
        list: &[
            step!(
                Action::WaitFor,
                "nav",
                "",
                "the sidebar of the conversations"
            ),
            step!(
                Action::Read,
                "a[href*='/app/']",
                "href",
                "the link of every conversation of the sidebar"
            ),
        ],
        read: &[
            step!(
                Action::Navigate,
                "",
                "https://manus.im/app/{id}",
                "the conversation"
            ),
            step!(
                Action::WaitFor,
                "main",
                "",
                "the page of the conversation"
            ),
            step!(
                Action::Read,
                "[class*='message']",
                "text",
                "every message of the thread"
            ),
        ],
        send: &[
            step!(
                Action::WaitFor,
                "textarea",
                "",
                "the box of the message"
            ),
            step!(
                Action::Type,
                "textarea",
                "{text}",
                "the message"
            ),
            step!(
                Action::PressKey,
                "textarea",
                "Enter",
                "the ENTER sends the message"
            ),
        ],
        settings: &[
            step!(
                Action::Navigate,
                "",
                "https://manus.im/settings",
                "the settings of the account"
            ),
            step!(
                Action::Read,
                "main",
                "text",
                "the settings, read as text"
            ),
        ],
        verified: false,
        note: "Manus only appears in the repository as a profile of a desktop client whose paths were never verified. The SELECTORS are NOT VERIFIED.",
    },
];

// / The recipe of a service by its name.
pub fn recipe(service: &str) -> Option<&'static Recipe> {
    RECIPES.iter().find(|r| r.service == service)
}

// / The names of every service that has a recipe.
pub fn services() -> Vec<&'static str> {
    RECIPES.iter().map(|r| r.service).collect()
}

// / The host of a URL (empty when it has none).
///
/// The `www.` is NOT part of it: the page of Kimi is at `www.kimi.com`
/// and the page of MiniMax at `www.minimax.io`, but the same service can
/// answer at `kimi.com` and at `minimax.io`: the two have to be the
// / same page of the same service.
pub fn host_of(url: &str) -> String {
    let host = url
        .split('/')
        .nth(2)
        .unwrap_or("")
        .trim()
        .to_ascii_lowercase();
    match host.strip_prefix("www.") {
        Some(rest) => rest.to_string(),
        None => host,
    }
}

// / The service of a URL, when it is the web of one of the services.
///
// / It is how the source of the hub knows that a page that the browser has
// / open belongs to a service: the host of the page is compared with the
// /host of the recipe.
pub fn service_of_url(url: &str) -> Option<&'static str> {
    let host = host_of(url);
    if host.is_empty() {
        return None;
    }
    RECIPES
        .iter()
        .find(|recipe| host_of(recipe.web_url) == host)
        .map(|recipe| recipe.service)
}

// / The recipe of a service as JSON (the table, for the UI and for the agent).
pub fn recipe_json(service: &str) -> Option<serde_json::Value> {
    let recipe = recipe(service)?;
    let steps = |list: &'static [Step]| -> serde_json::Value {
        serde_json::Value::Array(
            list.iter()
                .map(|s| {
                    serde_json::json!({
                        "action": format!("{:?}", s.action),
                        "selector": s.selector,
                        "value": s.value,
                        "note": s.note,
                    })
                })
                .collect(),
        )
    };
    Some(serde_json::json!({
        "service": recipe.service,
        "label": recipe.label,
        "web_url": recipe.web_url,
        "endpoints": {
            "list": recipe.endpoints.list,
            "read": recipe.endpoints.read,
            "send": recipe.endpoints.send,
            "verified": recipe.endpoints.verified,
        },
        "login": {
            "provider": recipe.login_provider,
            "start_url": recipe.login_start,
            "steps": steps(recipe.login_steps),
        },
        "list": steps(recipe.list),
        "read": steps(recipe.read),
        "send": steps(recipe.send),
        "settings": steps(recipe.settings),
        "verified": recipe.verified,
        "note": recipe.note,
    }))
}

# [cfg(test)]
mod tests {
    use super::*;

    # [test]
    fn every_service_of_the_owner_has_a_recipe() {
        // MEASURED (2026-12-04, the boss): the owner named EIGHT
        // services for the web versions: Claude, ChatGPT, Gemini, Grok,
        // DeepSeek, Kimi, MiniMax and Manus.  The table has exactly those
        // eight: a service that is not named has no recipe.
        for service in [
            "claude",
            "chatgpt",
            "gemini",
            "grok",
            "deepseek",
            "kimi",
            "minimax",
            "manus",
        ] {
            assert!(recipe(service).is_some(), "{} has no recipe", service);
        }
        assert_eq!(services().len(), 8);
    }

    # [test]
    fn the_google_login_is_shared_and_never_types_a_password() {
        let mut google = 0;
        for recipe in RECIPES {
            if recipe.login_provider == "google" {
                google += 1;
                assert!(recipe.login_steps.iter().any(|s| s.action == Action::Human));
            }
            // The only text that a recipe types is a PLACEHOLDER: the
            // daemon never types a password and never types a literal.
            for step in recipe
                .login_steps
                .iter()
                .chain(recipe.list.iter())
                .chain(recipe.read.iter())
                .chain(recipe.send.iter())
            {
                if step.action == Action::Type {
                    assert!(
                        step.value.contains('{') && step.value.contains('}'),
                        "{} types a literal: {}",
                        recipe.service,
                        step.value
                    );
                }
            }
        }
        // The owner named seven services (Gemini, MiniMax, Grok, ChatGPT,
        // Kimi, Claude and Manus); DeepSeek is the eighth one: its login
        // also offers Google.
        assert_eq!(google, 8);
    }

    # [test]
    fn the_email_login_also_stops_at_the_human() {
        // The table of the services that sign in with an email (none of the
        // eight of the owner today) has the same two rules: the daemon never
        // types a literal and it never types a password.
        assert!(EMAIL_STEPS.iter().any(|s| s.action == Action::Human));
        for step in EMAIL_STEPS {
            if step.action == Action::Type {
                assert!(
                    step.value.contains('{') && step.value.contains('}'),
                    "the email login types a literal: {}",
                    step.value
                );
            }
        }
    }

    # [test]
    fn no_recipe_claims_to_be_verified() {
        for recipe in RECIPES {
            assert!(!recipe.verified, "{} claims to be verified", recipe.service);
        }
    }
}
