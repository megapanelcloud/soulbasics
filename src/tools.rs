//! Offers the functions of `logic::tools` to AI agents as `soulbasics:tools`, which SoulMCP
//! reads. Without a reader nothing happens. They change data the way the commands do.
//!
//! A function answers with fields, or with `refused` and `text` when nothing has changed. An
//! error means that the call itself was wrong.

mod money;
mod places;

use std::collections::BTreeMap;
use std::time::{SystemTime, UNIX_EPOCH};

use soulshale_plugin::calls::{Call, Data};
use soulshale_plugin::{
    Concurrent, Ctx, Error, ErrorCode, Load, OfflinePlayer, Player, Result, Uuid, data,
};

use crate::SoulBasics;
use crate::core::Core;
use crate::game::accounts;
use crate::logic::ledger::{self, Admin};
use crate::logic::places::name as stored_name;
use crate::logic::tools::{self, Class, GUIDE, Id, Input, Kind, TOOLS, Tool};
use crate::logic::{ids, timing};
use crate::storage::kept;

/// The version of the agreement followed.
const VERSION: (u32, u32) = (1, 2);

/// Why a function gives no answer.
enum No {
    /// Nothing has changed; a reason and a sentence for the agent.
    Refused(&'static str, String),
    /// The call was wrong.
    Broken(Error),
}

impl From<Error> for No {
    fn from(error: Error) -> Self {
        No::Broken(error)
    }
}

type Done = std::result::Result<Data, No>;

fn wrong(field: &str, why: &str) -> Error {
    Error::new(
        ErrorCode::InvalidArgument,
        format!("the field {field} {why}"),
    )
}

/// A request, read by what the function's description says of its fields.
struct Request<'a> {
    tool: &'static Tool,
    data: &'a Data,
}

impl Request<'_> {
    fn input(&self, name: &str) -> Result<Input> {
        let found = self.tool.input.iter().find(|input| input.name == name);
        found
            .copied()
            .ok_or_else(|| wrong(name, "is not described"))
    }

    fn text(&self, name: &str) -> Result<String> {
        let text: String = self.data.get(name)?;
        match self.input(name)?.kind {
            Kind::Text(most) if text.chars().count() > most => Err(wrong(name, "is too long")),
            _ => Ok(text),
        }
    }

    /// A number in its range; 0 for one that may be missing and is.
    fn number(&self, name: &str) -> Result<f64> {
        let input = self.input(name)?;
        match self.data.get::<Option<f64>>(name)? {
            Some(value) if tools::fits(input, value) => Ok(value),
            Some(_) => Err(wrong(name, "is out of range")),
            None if !input.required => Ok(0.0),
            None => Err(wrong(name, "is missing")),
        }
    }

    /// The name of a home or warp in the form it is stored.
    fn name(&self) -> std::result::Result<String, No> {
        let typed = self.text("name")?;
        stored_name(&typed).ok_or_else(|| {
            let why = "A name has at most 32 letters, digits, _ and -.";
            No::Refused("invalid", why.to_owned())
        })
    }

    /// The player by name or UUID.
    fn player(&self, core: &Core) -> std::result::Result<(Uuid, String), No> {
        let typed = self.text("player")?;
        let found = match ids::parse(&typed) {
            Some(id) => {
                let player = Uuid::from_u128(id);
                let online = Player::new(player).name().ok();
                let stored = || {
                    core.store
                        .read(|t| ledger::name(t, &accounts::id(player)).map(str::to_owned))
                };
                // The server may know someone SoulBasics has never seen.
                let known = || OfflinePlayer::of(player).name().ok().flatten();
                let name = online.or_else(stored).or_else(known);
                name.map(|name| (player, name))
            }
            None => accounts::find(core, &typed),
        };
        found.ok_or_else(|| No::Refused("not-found", "No player is known by that.".to_owned()))
    }

    /// Which entries of a list of `total` are asked for, at most `most`.
    fn page(&self, total: usize, most: u32) -> Result<std::ops::Range<usize>> {
        let from = self.data.get("from")?;
        Ok(tools::page(total, from, self.data.get("limit")?, most))
    }
}

fn not_written() -> No {
    No::Refused("failed", "It could not be written.".to_owned())
}

/// What a change replaced, for the owner of the server.
enum Before {
    /// Everybody may read it: it goes into the server log.
    Open(String),
    /// Somebody's money or home: it goes into the plugin's own file, under the player.
    Private(Uuid, String),
}

fn count(n: usize) -> i64 {
    i64::try_from(n).unwrap_or(i64::MAX)
}

/// `before` takes what a change replaced: an answer may get lost, and must not tell what is
/// private.
fn run(core: &Core, request: &Request<'_>, before: &mut Option<Before>) -> Done {
    match request.tool.id {
        Id::Warps => places::warps(core, request),
        Id::WarpSet => places::warp_set(core, request, before),
        Id::WarpDelete => places::warp_delete(core, request, before),
        Id::SpawnSet => places::spawn_set(core, request, before),
        Id::Homes => places::homes(core, request),
        Id::HomeDelete => places::home_delete(core, request, before),
        Id::Balance => money::balance(core, request),
        Id::MoneyGive => money::change_money(core, request, Admin::Give, before),
        Id::MoneyTake => money::change_money(core, request, Admin::Take, before),
        Id::MoneySet => money::change_money(core, request, Admin::Set, before),
        Id::Balances => Err(No::Broken(Error::msg("this function answers later"))),
    }
}

/// Who calls, for the log: the plugin the server vouches for, and the agent it names.
fn caller(call: &Call<'_>) -> String {
    let by = call.data().field("_by");
    let agent = by.and_then(|by| by.get::<String>("agent").ok());
    match agent {
        Some(agent) => format!("{} (agent {})", call.caller(), tools::spoken(&agent)),
        None => call.caller().to_owned(),
    }
}

/// The fields of the request, as `name=value`.
fn given(call: &Call<'_>, tool: &Tool, keep: impl Fn(&str) -> bool) -> String {
    let with: Vec<String> = tool
        .input
        .iter()
        .filter(|input| keep(input.name))
        .filter_map(|input| match call.data().field(input.name)? {
            Data::Text(value) => Some(format!("{}={value}", input.name)),
            Data::Int(value) => Some(format!("{}={value}", input.name)),
            Data::Float(value) => Some(format!("{}={value}", input.name)),
            _ => None,
        })
        .collect();
    with.join(" ")
}

/// Notes a change: who made it and with what in the server log, and a private value that it
/// replaced in the plugin's own file.
fn log(core: &Core, call: &Call<'_>, tool: &Tool, before: Option<Before>) {
    let who = caller(call);
    let shown = given(call, tool, |name| tools::in_log(tool.id, name));
    match before {
        Some(Before::Open(before)) => {
            soulshale_plugin::info!("{who} used {}: {shown} (before: {before})", tool.name);
        }
        Some(Before::Private(player, before)) => {
            soulshale_plugin::info!("{who} used {}: {shown}", tool.name);
            let now = SystemTime::now().duration_since(UNIX_EPOCH);
            let line = format!(
                "{} {who} {} {} uuid={} (before: {before})",
                timing::date(now.map_or(0, |d| d.as_secs())),
                tool.name,
                given(call, tool, |_| true),
                ids::format(player.to_u128()),
            );
            // The change is made: this must not turn its answer into an error.
            if let Err(e) = core.store.kept.add(&line) {
                soulshale_plugin::warn!("{} cannot be written: {e}", kept::FILE);
            }
        }
        None => soulshale_plugin::info!("{who} used {}: {shown}", tool.name),
    }
}

/// `_by` can limit what a call may do: to say it beforehand only, or to one player, an area or a
/// number of blocks. No function here can keep to that, so none does anything then.
fn unheeded(request: &Data) -> Option<No> {
    let by = request.field("_by")?;
    let asks = |name| !matches!(by.field(name), None | Some(Data::Null));
    if !matches!(
        by.field("preview"),
        None | Some(Data::Null | Data::Bool(false))
    ) {
        return Some(No::Refused("no-preview", "There is no preview.".to_owned()));
    }
    ["player", "area", "blocks"].into_iter().any(asks).then(|| {
        let why = "This function cannot keep to _by.player, _by.area or _by.blocks.";
        No::Refused("not-heeded", why.to_owned())
    })
}

/// What goes back to the caller.
fn reply(done: Done) -> Result<Data> {
    match done {
        Ok(answer) => Ok(answer),
        Err(No::Refused(reason, text)) => Ok(data!({ "refused": reason, "text": text })),
        Err(No::Broken(error)) => Err(error),
    }
}

/// Answers a call of a function that changes or reads at once.
fn answer(core: &Core, tool: &'static Tool, call: &Call<'_>) -> Result<Data> {
    let request = Request {
        tool,
        data: call.data(),
    };
    let mut before = None;
    let done = match unheeded(call.data()) {
        Some(no) => Err(no),
        None => run(core, &request, &mut before),
    };
    if done.is_ok() && tool.class != Class::Read {
        log(core, call, tool, before);
    }
    reply(done)
}

/// The JSON Schema of one input.
fn schema(input: Input) -> Data {
    let text = input.text;
    match input.kind {
        Kind::Text(most) => data!({
            "type": "string", "maxLength": count(most), "description": text,
        }),
        Kind::World => data!({ "type": "string", "format": "world", "description": text }),
        Kind::Number(least, most) => data!({
            "type": "number", "minimum": least, "maximum": most, "description": text,
        }),
        Kind::Whole(least, most) => data!({
            "type": "integer", "minimum": least, "maximum": most, "description": text,
        }),
    }
}

/// A function as `describe` lists it.
fn listed(tool: &Tool) -> Data {
    let properties: BTreeMap<String, Data> = tool
        .input
        .iter()
        .map(|input| (input.name.to_owned(), schema(*input)))
        .collect();
    let required: Vec<&str> = tool
        .input
        .iter()
        .filter(|input| input.required)
        .map(|input| input.name)
        .collect();
    data!({
        "name": tool.name,
        "text": tool.text,
        "class": tool.class.word(),
        "private": tool.private,
        "foreign": tool.foreign,
        "input": data!({
            "type": "object",
            "properties": Data::Fields(properties),
            "required": required,
            "additionalProperties": false,
        }),
    })
}

fn describe() -> Data {
    let listed: Vec<Data> = TOOLS.iter().map(listed).collect();
    data!({ "guide": GUIDE, "tools": listed })
}

/// Offers the interface; the server withdraws it when the plugin stops or is reloaded.
pub fn register(load: &mut Load<SoulBasics, Concurrent>) -> Result<()> {
    let mut offer = load.offer("soulbasics:tools", VERSION);
    for tool in TOOLS {
        let at_once =
            move |this: &SoulBasics, _: &Ctx<'_>, call: &Call<'_>| answer(&this.core, tool, call);
        // None is open: a plugin in a sandbox needs the owner's approval for all of them.
        offer = match tool.id {
            Id::Balances => offer.restricted_later(tool.name, move |this, _, call, answer| {
                let data = call.data();
                match unheeded(data) {
                    Some(no) => answer.send(reply(Err(no))),
                    None => money::balances(&this.core, &Request { tool, data }, answer),
                }
            }),
            _ => offer.restricted(tool.name, at_once),
        };
    }
    offer
        .open("describe", |_: &SoulBasics, _, _| Ok(describe()))
        .register()?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tool(id: Id) -> &'static Tool {
        TOOLS.iter().find(|tool| tool.id == id).unwrap()
    }

    #[test]
    fn requests_are_read_as_described() {
        let data = data!({
            "name": "a".repeat(33),
            "x": 5,
            "y": 5000,
            "from": 1,
        });
        let request = Request {
            tool: tool(Id::WarpSet),
            data: &data,
        };
        assert!(request.text("name").is_err());
        // A whole number is a number too.
        assert_eq!(request.number("x"), Ok(5.0));
        assert!(request.number("y").is_err());
        assert!(request.number("z").is_err());
        assert_eq!(request.number("yaw"), Ok(0.0));
        assert_eq!(request.page(3, 100), Ok(1..3));
    }

    #[test]
    fn what_no_function_can_keep_to_is_refused() {
        let refused = |by: Data| {
            let request = data!({ "player": "Ann", "_by": by });
            match unheeded(&request) {
                Some(No::Refused(reason, _)) => Some(reason),
                _ => None,
            }
        };
        assert_eq!(refused(data!({ "agent": "a", "confirmed": true })), None);
        assert_eq!(refused(data!({ "preview": false })), None);
        assert_eq!(refused(data!({ "preview": true })), Some("no-preview"));
        assert_eq!(refused(data!({ "preview": "yes" })), Some("no-preview"));
        assert_eq!(refused(data!({ "player": "Ann" })), Some("not-heeded"));
        assert_eq!(refused(data!({ "area": data!({}) })), Some("not-heeded"));
        assert_eq!(refused(data!({ "blocks": 5 })), Some("not-heeded"));
    }

    #[test]
    fn the_description_lists_every_function_with_its_schema() {
        let described = describe();
        let listed: Vec<Data> = described.get("tools").unwrap();
        assert_eq!(listed.len(), TOOLS.len());
        let set = listed
            .iter()
            .find(|tool| tool.get::<String>("name").unwrap() == "warp.set")
            .unwrap();
        assert_eq!(set.get::<String>("class").unwrap(), "change");
        let input: Data = set.get("input").unwrap();
        let required: Vec<String> = input.get("required").unwrap();
        assert_eq!(required, ["name", "world", "x", "y", "z"]);
        let properties: Data = input.get("properties").unwrap();
        let world: Data = properties.get("world").unwrap();
        assert_eq!(world.get::<String>("format").unwrap(), "world");
        // The reader takes at most 64 kB.
        assert!(described.encode().unwrap().len() < 64 * 1024);
    }
}
