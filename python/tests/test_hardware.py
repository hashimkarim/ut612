"""Runs against a real meter with USB mode on: UT612=1 pytest python/tests."""
import os

import pytest

import ut612

pytestmark = pytest.mark.skipif(not os.environ.get("UT612"), reason="set UT612=1")


def test_reads_until_closed():
    (path,) = ut612.devices()
    with ut612.Meter(path) as meter:
        assert ut612.decode(meter.read().frame).frame[:2] == b"\x00\x0d"
        assert meter.next_reading().primary.text
    with pytest.raises(ut612.Ut612Error, match="closed"):
        meter.read()
