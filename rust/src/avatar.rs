// Chrome's 29 modern avatar pictures: 27..=55. 26 is the grey placeholder and
// has no file of its own.
pub const PLACEHOLDER: i32 = 26;
pub const FIRST: i32 = 27;
pub const COUNT: usize = 29;
pub const LAST: i32 = FIRST + COUNT as i32 - 1;

const ART: [(&str, &str); COUNT] = [
    ("origami_cat", "Origami Cat"),
    ("origami_corgi", "Origami Corgi"),
    ("origami_dragon", "Origami Dragon"),
    ("origami_elephant", "Origami Elephant"),
    ("origami_fox", "Origami Fox"),
    ("origami_monkey", "Origami Monkey"),
    ("origami_panda", "Origami Panda"),
    ("origami_penguin", "Origami Penguin"),
    ("origami_pinkbutterfly", "Origami Pink Butterfly"),
    ("origami_rabbit", "Origami Rabbit"),
    ("origami_unicorn", "Origami Unicorn"),
    ("illustration_basketball", "Basketball"),
    ("illustration_bike", "Bike"),
    ("illustration_bird", "Bird"),
    ("illustration_cheese", "Cheese"),
    ("illustration_football", "Football"),
    ("illustration_ramen", "Ramen"),
    ("illustration_sunglasses", "Sunglasses"),
    ("illustration_sushi", "Sushi"),
    ("illustration_tamagotchi", "Tamagotchi"),
    ("illustration_vinyl", "Vinyl"),
    ("abstract_avocado", "Avocado"),
    ("abstract_cappuccino", "Cappuccino"),
    ("abstract_icecream", "Ice Cream"),
    ("abstract_icewater", "Ice Water"),
    ("abstract_melon", "Melon"),
    ("abstract_onigiri", "Onigiri"),
    ("abstract_pizza", "Pizza"),
    ("abstract_sandwich", "Sandwich"),
];

pub fn is_picture(index: i32) -> bool {
    (FIRST..=LAST).contains(&index)
}

pub fn file(index: i32) -> Option<String> {
    is_picture(index).then(|| format!("avatar_{}.png", ART[(index - FIRST) as usize].0))
}

pub fn label(index: i32) -> &'static str {
    match index {
        PLACEHOLDER => "Chrome placeholder",
        i if is_picture(i) => ART[(i - FIRST) as usize].1,
        _ => "Unknown",
    }
}

pub fn url(index: i32) -> String {
    format!("chrome://theme/IDR_PROFILE_AVATAR_{index}")
}

pub fn from_url(url: Option<&str>) -> i32 {
    url.and_then(|u| u.rsplit_once('_')).and_then(|(_, n)| n.parse().ok()).unwrap_or(PLACEHOLDER)
}
