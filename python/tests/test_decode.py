"""Needs no meter: the frames were recorded from one."""
import pytest

import ut612

ESR = bytes.fromhex("000d013800022215 5a000300410a800d0a")
OPEN_LEADS = bytes.fromhex("000de05800014e2039430232c500a20d0a")


def test_a_capacitor():
    r = ut612.decode(ESR)
    assert str(r) == "Cs 87.25 µF, ESR 0.65 Ω, 120 Hz, hold"
    assert (r.primary.quantity, r.primary.unit, r.primary.value) == ("Cs", "farad", 87.25e-6)
    assert (r.secondary.quantity, r.secondary.unit, r.secondary.value) == ("ESR", "ohm", 0.65)
    assert (r.frequency, r.hold, r.auto_lcr, r.frame) == (120, True, False, ESR)


def test_open_leads_have_no_value():
    r = ut612.decode(OPEN_LEADS)
    assert (r.primary.state, r.primary.value, r.primary.text) == ("overload", None, "OL")
    assert r.secondary.unit is None


def test_errors():
    with pytest.raises(ValueError):
        ut612.decode(ESR[:-1])
    with pytest.raises(ut612.Ut612Error, match="unknown unit code"):
        ut612.decode(ESR[:8] + b"\xa3" + ESR[9:])
    with pytest.raises(ValueError):
        ut612.Meter(timeout=-1)
    with pytest.raises(ut612.Ut612Error, match="no UT612"):
        ut612.Meter("/dev/null")
