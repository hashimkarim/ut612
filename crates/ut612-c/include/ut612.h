/* C API for the ut612 Rust library: readings from a UNI-T UT612 LCR meter over
 * its USB cable.
 *
 * Functions that can fail return 0 on success and a negative code on failure;
 * ut612_last_error() then describes the failure for the calling thread.
 * Text is UTF-8.
 *
 * Link with -lut612_c (shared) or libut612_c.a plus -lpthread -ldl -lm.
 */
#ifndef UT612_H
#define UT612_H

#include <stdint.h>

#ifdef __cplusplus
extern "C" {
#endif

#define UT612_OK 0
#define UT612_ERR_ARGUMENT -1  /* NULL pointer or bad UTF-8 */
#define UT612_ERR_USB -2       /* USB failure, such as an unplugged cable */
#define UT612_ERR_NOT_FOUND -3 /* no meter, or several and no path given */
#define UT612_ERR_SILENT -4    /* nothing received: is USB mode on? */
#define UT612_ERR_FRAME -5     /* data not understood, or not from a UT612 */

/* Names as on the meter: s is the series and p the parallel equivalent. */
enum ut612_quantity {
    UT612_NONE = 0,
    UT612_LS, UT612_LP, UT612_CS, UT612_CP, UT612_RS, UT612_RP, UT612_DCR,
    UT612_D, UT612_Q, UT612_ESR, UT612_THETA
};

enum ut612_unit {
    UT612_NO_UNIT = 0, /* D and Q */
    UT612_OHM, UT612_HENRY, UT612_FARAD, UT612_PERCENT, UT612_DEGREE
};

enum ut612_state {
    UT612_NUMBER = 0,
    UT612_BLANK, UT612_DASHES,
    UT612_OVERLOAD, /* OL: out of range, as with open leads */
    UT612_OFF, UT612_ERROR, UT612_PASS, UT612_FAIL, UT612_OPEN, UT612_SHORT
};

/* One value on the display. */
typedef struct {
    int32_t quantity; /* enum ut612_quantity */
    int32_t state;    /* enum ut612_state */
    int32_t unit;     /* enum ut612_unit */
    double value;     /* in plain ohms, farads...; NaN unless a number */
    char text[24];    /* "4.700 nF", "OL" */
} ut612_value;

typedef struct {
    ut612_value primary;   /* the large value */
    ut612_value secondary; /* the small value */
    uint32_t frequency;    /* test frequency in Hz; 0 for DC resistance */
    /* 1 or 0. With any but auto_lcr set, the reading can be something other
     * than the live value of the part. */
    uint8_t auto_lcr, hold, relative, calibrating, sorting;
    uint8_t frame[17]; /* the frame this came from */
} ut612_reading;

typedef struct ut612_meter ut612_meter;

/* Description of the last failure on this thread, or "" if none. Valid until
 * the next call on this thread. */
const char *ut612_last_error(void);

/* Opens the meter at a path such as "/dev/hidraw3", or with NULL the only one
 * connected. Returns NULL on failure. Close with ut612_close(). */
ut612_meter *ut612_open(const char *path);
void ut612_close(ut612_meter *meter);

/* How long to wait for a reading, in milliseconds (default 3000). */
int ut612_set_timeout_ms(ut612_meter *meter, uint32_t ms);

/* A fresh reading: drops what arrived earlier and waits for the next one. */
int ut612_read(ut612_meter *meter, ut612_reading *out);

/* The reading after the previous one, for following the meter without gaps.
 * If the caller was slow, this can be an old one. */
int ut612_next_reading(ut612_meter *meter, ut612_reading *out);

/* Decodes a saved frame of 17 bytes. Needs no meter. */
int ut612_decode(const uint8_t *frame, ut612_reading *out);

#ifdef __cplusplus
}
#endif
#endif
