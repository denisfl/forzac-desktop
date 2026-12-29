use super::expand;

#[test]
fn table_of_english_numbers_leaves_no_digits() {
    let cases = [
        // Required examples from openspec/changes/voice-en/tasks.md
        ("In 1984", "In nineteen eighty-four"),
        ("10,000 men", "ten thousand men"),
        ("the 21st", "the twenty-first"),
        ("Henry VIII", "Henry the Eighth"),
        ("Chapter XIV", "Chapter fourteen"),
        // Years
        ("1900", "nineteen hundred"),
        ("1905", "nineteen oh five"),
        ("2000", "two thousand"),
        ("2005", "two thousand five"),
        ("2024", "twenty twenty-four"),
        ("In 1066, the battle began.", "In ten sixty-six, the battle began."),
        // Ranges
        ("1914–1918", "nineteen fourteen to nineteen eighteen"),
        ("1914-1918", "nineteen fourteen to nineteen eighteen"),
        ("pages 10–20", "pages ten to twenty"),
        ("1-5", "one to five"),
        // Cardinals
        ("0", "zero"),
        ("42", "forty-two"),
        ("1,234,567", "one million two hundred thirty-four thousand five hundred sixty-seven"),
        ("100", "one hundred"),
        ("205", "two hundred five"),
        // Ordinals
        ("1st", "first"),
        ("2nd", "second"),
        ("3rd", "third"),
        ("4th", "fourth"),
        ("11th", "eleventh"),
        ("12th", "twelfth"),
        ("13th", "thirteenth"),
        ("20th", "twentieth"),
        ("100th", "one hundredth"),
        ("1,001st", "one thousand first"),
        // Decimals
        ("3.14", "three point one four"),
        ("0.5", "zero point five"),
        ("1,234.56", "one thousand two hundred thirty-four point five six"),
        // Money
        ("$1", "one dollar"),
        ("$5", "five dollars"),
        ("$3.50", "three dollars fifty"),
        ("$3.05", "three dollars oh five"),
        ("$1,000", "one thousand dollars"),
        ("£10", "ten pounds"),
        ("£1", "one pound"),
        ("€2.99", "two euros ninety-nine"),
        // Percentages
        ("50%", "fifty percent"),
        ("3.5%", "three point five percent"),
        // Times
        ("9:00", "nine o'clock"),
        ("2:05", "two oh five"),
        ("14:30", "fourteen thirty"),
        // Roman numerals
        ("Part IV", "Part four"),
        ("Book II", "Book two"),
        ("Act III, Scene II", "Act three, Scene two"),
        ("Vol. IV", "Vol. four"),
        ("Louis XIV", "Louis the Fourteenth"),
        ("Charles I", "Charles the First"),
        ("George III", "George the Third"),
        // Pronoun "I" and ordinary uppercase words stay untouched
        ("I am here.", "I am here."),
        ("I saw him.", "I saw him."),
        ("MIX of styles", "MIX of styles"),
        // Huge number fallback leaves no digits
        (
            "12345678901234567890123",
            "one two three four five six seven eight nine zero one two three four five six seven eight nine zero one two three",
        ),
    ];

    for (input, expected) in cases {
        let got = expand(input);
        assert_eq!(got, expected, "input: {input:?}");
        assert!(!got.chars().any(|c| c.is_ascii_digit()), "digit left in output for {input:?}: {got:?}");
    }
}
