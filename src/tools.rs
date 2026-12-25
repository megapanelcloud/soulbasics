//! Offers the functions of `logic::tools` to AI agents as `soulbasics:tools`, which SoulMCP
//! reads. Without a reader nothing happens. They change data the way the commands do.
//!
//! A function answers with fields, or with `refused` and `text` when nothing has changed. An
//! error means that the call itself was wrong.

mod money;
mod places;

use std::collections::BTreeMap;

use soulshale_plugin::calls::{Call, Data};
use soulshale_plugin::{Concurrent, Ctx, Error, ErrorCode, Load, Player, Result, Uuid, data};

use crate::SoulBasics;
use crate::core::Core;
use crate::game::accounts;
use crate::logic::ids;
use crate::logic::ledger::{self, Admin};
use crate::logic::places::name as stored_name;
use crate::logic::tools::{self, Class, GUIDE, Id, Input, Kind, TOOLS, Tool};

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
                online.or_else(stored).map(|name| (player, name))
            }
            None => accounts::find(core, &typed),
        };
        found.ok_or_else(|| No::Refused("not-found", "No player is known by that.".to_owned()))
    }

    /// Which entries of a list of `total` are asked for.
    fn page(&self, total: usize) -> Result<std::ops::Range<usize>> {
        let from = self.data.get("from")?;
        Ok(tools::page(total, from, self.data.get("limit")?))
    }
}

fn not_written() -> No {
    No::Refused("failed", "It could not be written.".to_owned())
}

fn count(n: usize) -> i64 {
    i64::try_from(n).unwrap_or(i64::MAX)
}

/// `before` takes what a change destroys, for the log: its answer must not tell it.
fn run(core: &Core, request: &Request<'_>, before: &mut Option<String>) -> Done {
    match request.tool.id {
        Id::Warps => places::warps(core, request),
        Id::WarpSet => places::warp_set(core, request),
        Id::WarpDelete => places::warp_delete(core, request),
        Id::SpawnSet => places::spawn_set(core, request),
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

/// One line for each change: who made it, with what, and what was there before.
fn log(call: &Call<'_>, tool: &Tool, before: Option<&str>) {
    let mut with: Vec<String> = tool
        .input
        .iter()
        .filter_map(|input| match call.data().field(input.name)? {
            Data::Text(value) => Some(format!("{}={value}", input.name)),
            Data::Int(value) => Some(format!("{}={value}", input.name)),
            Data::Float(value) => Some(format!("{}={value}", input.name)),
            _ => None,
        })
        .collect();
    with.extend(before.map(|before| format!("(before: {before})")));
    soulshale_plugin::info!("{} used {}: {}", caller(call), tool.name, with.join(" "));
}

/// Answers a call of a function that changes or reads at once.
fn answer(core: &Core, tool: &'static Tool, call: &Call<'_>) -> Result<Data> {
    let request = Request {
        tool,
        data: call.data(),
    };
    let preview = call
        .data()
        .field("_by")
        .and_then(|by| by.get::<bool>("preview").ok());
    // Nothing here can say beforehand what it would do, so it must not do it then.
    let mut before = None;
    let done = match preview {
        Some(true) => Err(No::Refused("no-preview", "There is no preview.".to_owned())),
        _ => run(core, &request, &mut before),
    };
    match done {
        Ok(answer) => {
            if tool.class != Class::Read {
                log(call, tool, before.as_deref());
            }
            Ok(answer)
        }
        Err(No::Refused(reason, text)) => Ok(data!({ "refused": reason, "text": text })),
        Err(No::Broken(error)) => Err(error),
    }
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
                money::balances(&this.core, &Request { tool, data }, answer)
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
        assert_eq!(request.page(3), Ok(1..3));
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
