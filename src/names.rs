//! Telling boys' names from girls' names, so a new Bot gets a matching voice.
//! A small built-in list (no network): common first names in the UK and US,
//! plus a few assistant names. Names that are used for both, or that aren't
//! on the list, give no answer and the Bot keeps the default voice.

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Gender {
    Male,
    Female,
}

const MALE: &str = "
    aaron abdul abe abraham adam adrian ahmed aidan aiden alan alastair albert alec alexander
    alfie alfred ali alistair allan alonzo ambrose andre andrew andy angus anthony antonio
    archie arjun arnold arthur asher austin barry bart ben benedict benjamin bernard bert bill
    billy blake bob bobby boris brad bradley brandon brendan brett brian bruce bruno bryan
    buster byron caleb callum calvin cameron carl carlos cecil cedric charles chester christian
    christopher clarence clark clive colin connor conor craig curtis cyril dale damian damien
    dan daniel danny darren darryl dave david dean declan dennis derek desmond dexter diego
    dominic don donald doug douglas duke duncan dustin dylan eamon ed eddie edgar edmund
    eduardo edward edwin eli elijah elliot elliott elvis emil emmanuel enzo eric ernest ernie
    ethan eugene evan ezra fabian felix ferdinand fergus fernando finlay finley finn floyd
    francis francisco frank franklin fraser fred freddie frederick gabriel gareth garry gary
    gavin geoff geoffrey george gerald gerard gilbert giles glen glenn gordon graham grant greg
    gregory griffin guy hal hamish hank harold harrison harry harvey hassan hector henry
    herbert howard hugh hugo humphrey hunter iain ian ibrahim igor isaac isaiah ivan jack
    jackson jacob jake jamal james jared jarvis jason jasper javier jeff jeffrey jeremy jerome
    jerry jim jimmy joe joel joey john johnny jon jonah jonathan jonny jorge jose joseph josh
    joshua juan jude julian julius justin kai karl keith kelvin ken kenneth kenny kevin kieran
    kirk kurt kyle lance larry laurence lawrence leo leon leonard leroy lewis liam lionel lloyd
    logan louie louis luca lucas luis luke malcolm marc marcus mario mark marshall martin
    marvin mason matt matthew maurice max maxwell melvin michael mick mickey miguel mike miles
    milo mitchell mohammad mohammed monty morris muhammad murray nathan nathaniel neil nelson
    nicholas nick nigel noah noel norman oliver ollie omar oscar oswald otis otto owen pablo
    parker patrick paul pedro percy pete peter phil philip phillip pierce piers quentin rafael
    ralph ramon randall randy raphael ray raymond reece reggie reginald rex rhys ricardo
    richard rick ricky rob robert roberto rocky rod rodney roger roland rolf ron ronald ronnie
    rory ross roy ruben rudy rupert russell ryan samuel sanjay scott sean sebastian seth shane
    shaun sid simon spencer stanley stefan stephen steve steven stewart stuart ted teddy
    terence theo theodore thomas tim timothy toby todd tom tommy tony travis trevor tristan
    troy tyler victor vince vincent wade walter warren wayne wesley wilfred will william willie
    winston wyatt xavier zach zachary zack zane
";

const FEMALE: &str = "
    tess tessa penny
    abby abigail ada adele adeline agatha agnes aisha alana alexa alexandra alexis alice alicia
    alison alyssa amanda amber amelia amy anastasia andrea angela angelina angie anita ann anna
    annabel annabelle anne annette annie antonia april arabella aria ariana arianna audrey ava
    barbara beatrice becky belinda bella bernadette beth bethany betsy betty beverley beverly
    bianca bonnie brenda bridget brittany brooke camilla candice cara carla carmen carol
    caroline carolyn cassandra cassie catherine cathy cecilia celia charlotte chelsea cheryl
    chloe christina christine cindy claire clara clare claudia colette connie cora cortana
    courtney crystal cynthia daisy daphne darcy dawn debbie deborah debra deirdre delia denise
    diana diane dolly donna dora doris dorothy dot dottie edith eileen elaine eleanor elena
    eliza elizabeth ella ellen ellie eloise elsa elsie emily emma erica erin esme esther ethel
    eva eve evelyn evie faith fatima felicity fiona flora florence frances freya gabriella
    gabrielle gemma georgia georgina geraldine gillian gina ginny gloria grace greta gwen
    gwendolyn hailey hannah harriet hazel heather heidi helen helena hilary holly hope ida
    imogen ingrid irene iris isabel isabella isabelle isla ivy jackie jacqueline jade jane
    janet janice jasmine jean jeanette jennifer jenny jess jessica jill joan joanna joanne
    jocelyn josephine joy joyce judith judy julia julie juliet june karen kate katherine
    kathleen kathryn kathy katie kayla kimberly kirsty kitty lara laura lauren leah leila lena
    lily linda lindsay lisa liz lizzie lois lola lorna lorraine louise lucia lucy luna lydia
    lynn mabel madeleine madison maggie maisie mandy marcia margaret margot maria marian marie
    marilyn marion marjorie martha mary matilda maureen maya megan melanie melissa mia michelle
    mildred millie minnie miranda miriam molly monica muriel nadia nancy naomi natalie natasha
    nell nellie nicola nicole nina nora norma olive olivia paige pamela patricia paula pauline
    peggy penelope penny philippa phoebe polly poppy priscilla rachel rebecca regina renee rita
    roberta robyn rosa rosalind rose rosemary rosie ruby ruth sabrina sadie sally samantha
    sandra sara sarah scarlett selina serena sharon sheila shirley sienna silvia simone siri
    sofia sonia sophia sophie stacey stella stephanie sue susan suzanne sylvia tabitha tamara
    tanya tara teresa tessa theresa tiffany tilly tina tracey tracy trixie trudy ursula valerie
    vanessa vera veronica victoria violet virginia vivian wanda wendy whitney willow winifred
    yasmin yvonne zara zoe zoey
";

/// Used for both boys and girls: no guess.
const BOTH: &str = "
    alex ash ashley assistant avery billie bobbie bot bots buddy casey charlie chris dakota
    drew emerson frankie harley hayden helper jaden jamie jesse jo jordan jules kelly kim lee
    morgan nicky pat peyton quinn reese remy riley river robin rowan sage sam shannon sidney
    skyler sydney taylor terry toni
";

/// The first word of a Bot's name, in lower case letters only.
fn first_name(name: &str) -> String {
    name.split(|c: char| !c.is_alphabetic() && c != '\'' && c != '-')
        .find(|w| w.chars().any(|c| c.is_alphabetic()))
        .unwrap_or("")
        .chars()
        .filter(|c| c.is_alphabetic())
        .flat_map(|c| c.to_lowercase())
        .collect()
}

fn listed(list: &str, word: &str) -> bool {
    !word.is_empty() && list.split_whitespace().any(|w| w == word)
}

/// Whether `name` is a boy's or a girl's name, if the list knows.
pub fn gender(name: &str) -> Option<Gender> {
    let n = first_name(name);
    if listed(BOTH, &n) {
        None
    } else if listed(MALE, &n) {
        Some(Gender::Male)
    } else if listed(FEMALE, &n) {
        Some(Gender::Female)
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_are_told_apart() {
        assert_eq!(gender("George"), Some(Gender::Male));
        assert_eq!(gender("rick"), Some(Gender::Male));
        assert_eq!(gender("Dottie"), Some(Gender::Female));
        assert_eq!(gender("  Emma Watson"), Some(Gender::Female));
        assert_eq!(gender("Sam"), None);
        assert_eq!(gender("Alex"), None);
        assert_eq!(gender("Zorblax"), None);
        assert_eq!(gender(""), None);
        assert_eq!(gender("🤖"), None);
    }

    #[test]
    fn lists_dont_overlap() {
        for w in MALE.split_whitespace() {
            assert!(!listed(FEMALE, w) && !listed(BOTH, w), "{w}");
        }
        for w in FEMALE.split_whitespace() {
            assert!(!listed(BOTH, w), "{w}");
        }
    }
}
