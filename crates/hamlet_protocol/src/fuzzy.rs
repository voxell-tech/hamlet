//! Finding an agent by part of its name, its hamlet's name, or both
//! as `hamlet.agent`.

/// How well a query matches: lower is better.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Score(pub u32);

/// The cost of a text that starts with the query, and of one that
/// holds it, and of one that holds its letters in order.
const STARTS: u32 = 0;
const HOLDS: u32 = 1_000;
const SPREAD: u32 = 2_000;
/// The cost of an address that starts with the query.
const ADDRESS: u32 = 4_000;

/// How well `query`, as typed after the `@`, names an agent called
/// `agent` in the hamlet `hamlet` with the address `address`; None
/// when it does not.
///
/// The query is lower-cased and matched as letters in order, so
/// `lea` and `hl.lea` find "Hamlet Lead" in "Hamlet". A query with a
/// dot is a part of the hamlet's name, then a part of the agent's;
/// either may be empty. Without one, a part of either name does.
/// The address is matched by its start only.
pub fn score(
    query: &str,
    hamlet: Option<&str>,
    agent: &str,
    address: &str,
) -> Option<Score> {
    let query = query.trim().to_lowercase();
    let (agent, address) =
        (agent.to_lowercase(), address.to_lowercase());
    let hamlet = hamlet.map(str::to_lowercase);
    let mut best = Vec::new();
    // A dot may be a part of a name, so the whole is tried too.
    if let Some((of_hamlet, of_agent)) = query.split_once('.') {
        let side = |part: &str, text: Option<&str>| match part {
            "" => Some(0),
            part => cost(part, text?),
        };
        let dotted = side(of_hamlet, hamlet.as_deref())
            .zip(side(of_agent, Some(&agent)));
        best.extend(dotted.map(|(a, b)| a + b));
    }
    best.extend(cost(&query, &agent));
    best.extend(
        hamlet.as_deref().and_then(|hamlet| cost(&query, hamlet)),
    );
    if address.starts_with(&query) {
        best.push(ADDRESS);
    }
    best.into_iter().min().map(Score)
}

/// The cost of `query` in `text`, both lower-case.
fn cost(query: &str, text: &str) -> Option<u32> {
    if text.starts_with(query) {
        return Some(STARTS);
    }
    if let Some(at) = text.find(query) {
        let at = text[..at].chars().count() as u32;
        return Some(HOLDS + at);
    }
    // The letters in order, the cost the gaps between them.
    let mut gaps = 0;
    let mut last = None;
    let mut letters = query.chars().peekable();
    for (at, letter) in text.chars().enumerate() {
        if letters.peek() == Some(&letter) {
            letters.next();
            if let Some(last) = last {
                gaps += (at - last - 1) as u32;
            }
            last = Some(at);
        }
    }
    letters.peek().is_none().then_some(SPREAD + gaps)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lead(query: &str) -> Option<u32> {
        score(query, Some("Hamlet"), "Hamlet Lead", "agent#2")
            .map(|score| score.0)
    }

    #[test]
    fn a_part_of_the_agents_name_finds_it() {
        assert_eq!(lead("ham"), Some(STARTS));
        assert!(lead("lead") > lead("ham"));
        assert!(lead("lead").is_some());
        assert!(lead("hlead").is_some());
    }

    #[test]
    fn a_part_of_the_hamlets_name_finds_it() {
        let miller =
            |query| score(query, Some("Mill Town"), "Ada", "agent#9");
        assert!(miller("mill").is_some());
        assert!(miller("town").is_some());
        assert_eq!(miller("mill"), Some(Score(STARTS)));
        assert_eq!(miller("zzz"), None);
    }

    #[test]
    fn hamlet_dot_agent_finds_by_a_part_of_each() {
        assert!(lead("hamlet.lead").is_some());
        assert!(lead("hl.lea").is_some());
        assert!(lead("ham.").is_some());
        assert!(lead(".lead").is_some());
        // The hamlet's part must be the hamlet's.
        assert_eq!(lead("zz.lead"), None);
        assert_eq!(lead("hl.xyz"), None);
        // A hamlet that is not known has no part to match.
        assert_eq!(
            score("hl.lea", None, "Hamlet Lead", "agent#2"),
            None
        );
        assert!(
            score(".lea", None, "Hamlet Lead", "agent#2").is_some()
        );
    }

    #[test]
    fn case_does_not_matter() {
        assert_eq!(lead("HAMLET.LEAD"), lead("hamlet.lead"));
        assert_eq!(lead("LeAd"), lead("lead"));
    }

    #[test]
    fn nothing_that_is_not_there_matches() {
        assert_eq!(lead("xyz"), None);
        assert_eq!(lead("dael"), None);
        assert_eq!(lead("hamlet.x"), None);
    }

    #[test]
    fn the_address_matches_by_its_start() {
        assert!(lead("agent#2").is_some());
        assert!(lead("agent#").is_some());
        assert_eq!(lead("gent#2"), None);
        // A name is better than the address.
        assert!(
            score("a", None, "Ada", "agent#2")
                < score("agen", None, "Bob", "agent#2")
        );
    }

    #[test]
    fn an_empty_query_matches_everything_equally() {
        assert_eq!(lead(""), Some(STARTS));
        assert_eq!(lead("  "), Some(STARTS));
    }

    #[test]
    fn the_nearer_the_start_and_the_fewer_the_gaps_the_better() {
        let of = |query| score(query, None, "Hamlet Lead", "agent#2");
        // Starting the name, holding it, then only its letters.
        assert!(of("ham") < of("lead"));
        assert!(of("lead") < of("hlad"));
        // A tighter spread beats a looser one.
        let tight = score("ac", None, "abc", "x");
        let loose = score("ac", None, "abbbc", "x");
        assert!(tight < loose);
        // A name's tie is for the caller to break.
        assert_eq!(
            score("ada", None, "Ada", "x"),
            score("ada", None, "Ada", "y")
        );
    }

    #[test]
    fn a_dot_in_a_name_is_still_matched() {
        assert!(
            score("v1.2", None, "Mira v1.2", "agent#4").is_some()
        );
    }
}
