/* Prints one reading from the meter.
 * Build: see the README ("C"). Usage: ./read [path] */
#include <stdio.h>
#include "ut612.h"

int main(int argc, char **argv) {
    ut612_meter *meter = ut612_open(argc > 1 ? argv[1] : NULL);
    if (!meter) {
        fprintf(stderr, "open: %s\n", ut612_last_error());
        return 1;
    }
    ut612_reading r;
    int rc = ut612_read(meter, &r);
    ut612_close(meter);
    if (rc != UT612_OK) {
        fprintf(stderr, "error %d: %s\n", rc, ut612_last_error());
        return 1;
    }
    printf("%s | %s | %u Hz\n", r.primary.text, r.secondary.text, r.frequency);
    if (r.primary.state == UT612_NUMBER && r.primary.unit == UT612_FARAD)
        printf("a capacitor of %g F\n", r.primary.value);
    return 0;
}
