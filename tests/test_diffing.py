from prompt_compressor.diffing import word_diff
from prompt_compressor.models import DiffOp


def _join(ops, types):
    return "".join(o.text for o in ops if o.type in types)


def test_equal_when_identical():
    ops = word_diff("hello world", "hello world")
    assert all(o.type == "equal" for o in ops)
    assert "".join(o.text for o in ops) == "hello world"


def test_deletions_reconstruct_original():
    original = "please kindly summarize the following long document for me"
    compressed = "summarize following document"
    ops = word_diff(original, compressed)

    # equal + delete segments must rebuild the original exactly.
    rebuilt = _join(ops, {"equal", "delete"})
    assert rebuilt == original
    # equal + insert segments must rebuild the compressed text exactly.
    assert _join(ops, {"equal", "insert"}) == compressed
    # something must have been marked removed.
    assert any(o.type == "delete" for o in ops)


def test_adjacent_same_type_coalesced():
    ops = word_diff("a b c d", "a d")
    # No two adjacent ops share a type.
    for prev, nxt in zip(ops, ops[1:]):
        assert prev.type != nxt.type


def test_empty_inputs():
    assert word_diff("", "") == []
    ops = word_diff("kept removed", "kept")
    assert any(o.type == "delete" and "removed" in o.text for o in ops)
