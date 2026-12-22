pub struct Artifact {
    pub name: &'static str,
    pub period: &'static str,
    pub text: &'static str,
}

pub const ARTIFACTS: [Artifact; 10] = [
    Artifact {
        name: "Herodian oil lamp",
        period: "1st century BCE – 1st century CE",
        text: "A small clay lamp with a knife-trimmed nozzle. Filled with olive oil and fitted with a wick, it lit homes in the last generations of the Second Temple.",
    },
    Artifact {
        name: "Stamped royal jar handle",
        period: "Late 8th century BCE",
        text: "Its seal reads “lamelekh”, “belonging to the king”, in ancient Hebrew letters. Jars like this are linked to King Hezekiah of Judah.",
    },
    Artifact {
        name: "Yehud coin",
        period: "4th century BCE",
        text: "A tiny silver coin marked “Yehud”, the name of the province of Judah under the Persian Empire.",
    },
    Artifact {
        name: "Clay seal impression",
        period: "8th – 6th century BCE",
        text: "A bulla: a lump of clay that sealed a tied-up document. The papyrus has rotted away, but the owner’s seal is still pressed into the clay.",
    },
    Artifact {
        name: "Stone cup",
        period: "1st century BCE – 1st century CE",
        text: "Carved from soft chalk. Many Jews of the Second Temple period used stone vessels because, unlike pottery, stone does not become ritually impure.",
    },
    Artifact {
        name: "Shekel weight",
        period: "Late 8th – 7th century BCE",
        text: "A polished, dome-shaped limestone weight. Before coins, a shekel was a weight of about 11 grams, and merchants balanced silver against stones like this.",
    },
    Artifact {
        name: "Sling stone",
        period: "Iron Age",
        text: "A rounded stone about the size of a tennis ball, hurled from a leather sling. Many were found at Lachish, which the Assyrians besieged in 701 BCE.",
    },
    Artifact {
        name: "Tyrian shekel",
        period: "2nd century BCE – 1st century CE",
        text: "A heavy coin of high-quality silver, minted in Tyre. This was the coinage used to pay the yearly half-shekel to the Temple in Jerusalem.",
    },
    Artifact {
        name: "Coin of the Great Revolt",
        period: "67 – 68 CE",
        text: "A bronze coin struck by Jewish rebels against Rome. It shows a jar on one side, a vine leaf on the other, and the words “Freedom of Zion”.",
    },
    Artifact {
        name: "Ostracon",
        period: "Early 6th century BCE",
        text: "A broken piece of pottery reused as notepaper, with Hebrew writing in ink. Letters like this were found in the fortresses of Arad and Lachish.",
    },
];
