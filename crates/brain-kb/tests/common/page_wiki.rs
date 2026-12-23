//! A wiki with a page that holds text, a page it links to and two integrated claims, for the
//! tests of the page text (Story 10).

use brain_core::actor::{AccessLevel, Actor};
use brain_core::ids::{ClaimId, ModelIdentityId, PageId, PageVersionId};
use brain_kb::page_text::{open_page, save_page_text, PageText};
use brain_kb::pages::add_page;
use brain_store::db::Transactions;
use brain_store::wiki_repo::PageKind;
use uuid::Uuid;

use super::{cart, integrate, pendulum, seed, test_db, TestDb, World};

pub struct Wiki {
    pub test: TestDb,
    pub world: World,
    /// The page that holds the text.
    pub page: PageId,
    /// The page the text links to.
    pub target: PageId,
    pub pendulum: ClaimId,
    pub cart: ClaimId,
}

pub fn wiki() -> Wiki {
    let test = test_db();
    let world = World::new();
    let page = seed(&test);
    let target = test
        .write(|tx| add_page(tx, &Actor::User, "Physik", "Schwingung", PageKind::Concept))
        .unwrap()
        .id;
    let pendulum = integrate(&test, &world, pendulum(page));
    let cart = integrate(&test, &world, cart(&world, page));
    Wiki {
        test,
        world,
        page,
        target,
        pendulum,
        cart,
    }
}

pub fn assistant() -> Actor {
    Actor::Assistant {
        model_identity_id: ModelIdentityId::from_uuid(Uuid::from_u128(7)),
    }
}

pub fn agent(level: AccessLevel) -> Actor {
    Actor::agent("helfer", level).unwrap()
}

impl Wiki {
    pub fn first_text(&self) -> String {
        format!(
            "---\nfach: Physik\nthemen: [Mechanik, Schwingung]\n---\n\
             Das Pendel hat die Masse 0,50 kg {{{{claim:{}}}}}. Der Wagen hat 2 kg {{{{claim:{}}}}}.\n\n\
             Das ist meine Vermutung zur [[Schwingung]]. #mechanik\n",
            self.pendulum, self.cart
        )
    }

    pub fn save(&self, text: &str, parent: Option<PageVersionId>) -> PageVersionId {
        save_page_text(
            &self.test,
            &self.world.env(),
            &Actor::User,
            self.page,
            text,
            "edit",
            parent,
        )
        .unwrap()
        .id
    }

    pub fn open(&self, page: PageId) -> PageText {
        self.test
            .read(|db| open_page(db, &self.world.env(), &Actor::User, page))
            .unwrap()
    }
}
