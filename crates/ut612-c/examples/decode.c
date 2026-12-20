/* Decodes two saved frames and checks every field against the header. Needs no
 * meter: CI runs it. */
#undef NDEBUG
#include <assert.h>
#include <math.h>
#include <stdio.h>
#include <string.h>
#include "ut612.h"

int main(void) {
    const uint8_t esr[17] = {0x00, 0x0d, 0x01, 0x38, 0x00, 0x02, 0x22, 0x15, 0x5a,
                             0x00, 0x03, 0x00, 0x41, 0x0a, 0x80, 0x0d, 0x0a};
    ut612_reading r;
    assert(ut612_decode(esr, &r) == UT612_OK);
    assert(r.primary.quantity == UT612_CS);
    assert(r.primary.state == UT612_NUMBER);
    assert(r.primary.unit == UT612_FARAD);
    assert(r.primary.value == 87.25e-6);
    assert(strcmp(r.primary.text, "87.25 µF") == 0);
    assert(r.secondary.quantity == UT612_ESR);
    assert(r.secondary.unit == UT612_OHM);
    assert(r.secondary.value == 0.65);
    assert(r.frequency == 120);
    assert(r.hold == 1 && !r.auto_lcr && !r.relative && !r.calibrating && !r.sorting);
    assert(memcmp(r.frame, esr, sizeof esr) == 0);

    const uint8_t open_leads[17] = {0x00, 0x0d, 0xe0, 0x58, 0x00, 0x01, 0x4e, 0x20, 0x39,
                                    0x43, 0x02, 0x32, 0xc5, 0x00, 0xa2, 0x0d, 0x0a};
    assert(ut612_decode(open_leads, &r) == UT612_OK);
    assert(r.primary.quantity == UT612_LP);
    assert(r.primary.state == UT612_OVERLOAD);
    assert(isnan(r.primary.value));
    assert(r.secondary.quantity == UT612_Q);
    assert(r.secondary.state == UT612_DASHES);
    assert(r.secondary.unit == UT612_NO_UNIT);
    assert(r.auto_lcr == 1 && !r.hold);

    uint8_t bad[17];
    memcpy(bad, esr, sizeof bad);
    bad[8] = 0xa3;
    assert(ut612_decode(bad, &r) == UT612_ERR_FRAME);
    assert(strstr(ut612_last_error(), "unknown unit code"));
    assert(ut612_decode(NULL, &r) == UT612_ERR_ARGUMENT);
    assert(ut612_read(NULL, &r) == UT612_ERR_ARGUMENT);
    ut612_close(NULL);
    puts("ok");
    return 0;
}
