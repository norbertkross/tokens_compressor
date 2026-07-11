from prompt_compressor.tokens import count_words, stats_for


def test_count_words():
    assert count_words("") == 0
    assert count_words("one two three") == 3
    assert count_words("  spaced   out  ") == 2


def test_stats_for_basic():
    s = stats_for("hello world")
    assert s.characters == 11
    assert s.words == 2
    assert s.tokens > 0


def test_empty_stats():
    s = stats_for("")
    assert s.characters == 0
    assert s.words == 0
    assert s.tokens == 0
