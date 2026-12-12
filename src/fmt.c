#include <stdarg.h>
#include <stddef.h>
#include <stdint.h>
#include <stdio.h>
#include <string.h>

double strtod(const char *, char **);
double frexp(double, int *);
long lrint(double);
double scalbn(double, int);
double acosh(double);

static void emit(char *out, size_t size, size_t *written, char byte) {
    if (out && *written + 1 < size) {
        out[*written] = byte;
    }
    *written += 1;
}

static void emit_text(char *out, size_t size, size_t *written, const char *text, int text_len,
                      int width, int left, int zero, char sign) {
    int padding = width - text_len - (sign ? 1 : 0);
    int index;
    if (padding < 0) {
        padding = 0;
    }
    if (!left && !zero) {
        for (index = 0; index < padding; index++) {
            emit(out, size, written, ' ');
        }
    }
    if (sign) {
        emit(out, size, written, sign);
    }
    if (!left && zero) {
        for (index = 0; index < padding; index++) {
            emit(out, size, written, '0');
        }
    }
    for (index = 0; index < text_len; index++) {
        emit(out, size, written, text[index]);
    }
    if (left) {
        for (index = 0; index < padding; index++) {
            emit(out, size, written, ' ');
        }
    }
}

static int unsigned_text(char *tmp, unsigned long long value, int base, int upper) {
    static const char digits[] = "0123456789abcdef";
    char reversed[32];
    int count = 0;
    int index;
    if (value == 0) {
        tmp[0] = '0';
        return 1;
    }
    while (value > 0 && count < (int)sizeof(reversed)) {
        int digit = (int)(value % (unsigned)base);
        reversed[count++] = upper && digit >= 10 ? (char)('A' + digit - 10) : digits[digit];
        value /= (unsigned)base;
    }
    for (index = 0; index < count; index++) {
        tmp[index] = reversed[count - 1 - index];
    }
    return count;
}

int vsnprintf(char *str, size_t size, const char *fmt, va_list ap) {
    size_t written = 0;
    while (*fmt) {
        int zero = 0;
        int plus = 0;
        int left = 0;
        int space = 0;
        int width = 0;
        int precision = -1;
        int length = 0;
        char spec;
        char tmp[64];
        const char *text;
        int text_len;
        char sign = 0;
        if (*fmt != '%') {
            emit(str, size, &written, *fmt++);
            continue;
        }
        fmt++;
        if (*fmt == '%') {
            emit(str, size, &written, '%');
            fmt++;
            continue;
        }
        for (;;) {
            if (*fmt == '0') {
                zero = 1;
            } else if (*fmt == '+') {
                plus = 1;
            } else if (*fmt == '-') {
                left = 1;
            } else if (*fmt == ' ') {
                space = 1;
            } else if (*fmt == '#') {
                /* alternate form is unused by the formats the engine emits */
            } else {
                break;
            }
            fmt++;
        }
        if (*fmt == '*') {
            width = va_arg(ap, int);
            fmt++;
            if (width < 0) {
                left = 1;
                width = -width;
            }
        } else {
            while (*fmt >= '0' && *fmt <= '9') {
                width = width * 10 + (*fmt - '0');
                fmt++;
            }
        }
        if (*fmt == '.') {
            fmt++;
            precision = 0;
            if (*fmt == '*') {
                precision = va_arg(ap, int);
                fmt++;
            } else {
                while (*fmt >= '0' && *fmt <= '9') {
                    precision = precision * 10 + (*fmt - '0');
                    fmt++;
                }
            }
        }
        if (*fmt == 'l') {
            length = 1;
            fmt++;
            if (*fmt == 'l') {
                length = 2;
                fmt++;
            }
        } else if (*fmt == 'z') {
            length = 3;
            fmt++;
        } else if (*fmt == 'h') {
            fmt++;
            if (*fmt == 'h') {
                fmt++;
            }
        }
        spec = *fmt ? *fmt++ : 0;
        text = tmp;
        text_len = 0;
        if (spec == 's') {
            const char *value = va_arg(ap, const char *);
            if (!value) {
                value = "(null)";
            }
            text = value;
            while (text[text_len] && (precision < 0 || text_len < precision)) {
                text_len++;
            }
            zero = 0;
        } else if (spec == 'c') {
            tmp[0] = (char)va_arg(ap, int);
            text_len = 1;
            zero = 0;
        } else if (spec == 'd' || spec == 'i' || spec == 'u' || spec == 'x' || spec == 'X' ||
                   spec == 'o' || spec == 'p') {
            unsigned long long magnitude;
            int base = 10;
            int upper = spec == 'X';
            if (spec == 'p') {
                magnitude = (unsigned long long)(uintptr_t)va_arg(ap, void *);
                base = 16;
            } else if (spec == 'd' || spec == 'i') {
                long long value;
                if (length == 2) {
                    value = va_arg(ap, long long);
                } else if (length == 1) {
                    value = va_arg(ap, long);
                } else {
                    value = va_arg(ap, int);
                }
                if (value < 0) {
                    sign = '-';
                    magnitude = (unsigned long long)(-(value + 1)) + 1;
                } else {
                    magnitude = (unsigned long long)value;
                    if (plus) {
                        sign = '+';
                    } else if (space) {
                        sign = ' ';
                    }
                }
            } else {
                if (spec == 'x' || spec == 'X') {
                    base = 16;
                } else if (spec == 'o') {
                    base = 8;
                }
                if (length == 2) {
                    magnitude = va_arg(ap, unsigned long long);
                } else if (length == 1 || length == 3) {
                    magnitude = va_arg(ap, unsigned long);
                } else {
                    magnitude = va_arg(ap, unsigned int);
                }
            }
            if (precision == 0 && magnitude == 0) {
                text_len = 0;
            } else {
                text_len = unsigned_text(tmp, magnitude, base, upper);
            }
        } else {
            emit(str, size, &written, '%');
            if (spec) {
                emit(str, size, &written, spec);
            }
            continue;
        }
        emit_text(str, size, &written, text, text_len, width, left, zero, sign);
    }
    if (size > 0 && str) {
        size_t term = written < size ? written : size - 1;
        str[term] = 0;
    }
    return written > 0x7fffffff ? 0x7fffffff : (int)written;
}

int snprintf(char *str, size_t size, const char *fmt, ...) {
    va_list ap;
    int wrote;
    va_start(ap, fmt);
    wrote = vsnprintf(str, size, fmt, ap);
    va_end(ap);
    return wrote;
}

int printf(const char *fmt, ...) {
    (void)fmt;
    return 0;
}

int vfprintf(FILE *file, const char *fmt, va_list ap) {
    (void)file;
    (void)fmt;
    (void)ap;
    return 0;
}

int puts(const char *text) {
    (void)text;
    return 0;
}

size_t fwrite(const void *ptr, size_t size, size_t count, FILE *file) {
    (void)ptr;
    (void)file;
    return size * count;
}

int qg_fmt_probe(void) {
    char buf[64];
    char *end = 0;
    int exponent = 0;
    double mantissa;
    int wrote = snprintf(buf, sizeof(buf), "%04d-%02d-%02dT%02d:%02d:%02d.%03dZ", 1970, 1, 1, 0, 0,
                         0, 0);
    if (wrote != 24 || strcmp(buf, "1970-01-01T00:00:00.000Z") != 0) {
        return 0;
    }
    wrote = snprintf(buf, sizeof(buf), "%.3s %02d %0*d", "Thursday", 3, 4, 1970);
    if (strcmp(buf, "Thu 03 1970") != 0) {
        return 0;
    }
    if (strtod("1.5e1]", &end) != 15.0 || !end || *end != ']') {
        return 0;
    }
    mantissa = frexp(8.0, &exponent);
    if (mantissa != 0.5 || exponent != 4) {
        return 0;
    }
    if (lrint(1.5) != 2 || scalbn(1.5, 2) != 6.0 || acosh(1.0) != 0.0) {
        return 0;
    }
    if (!memchr("abc", 'b', 3) || !strchr("abc", 'c') || !strrchr("ab/c", '/')) {
        return 0;
    }
    return 1;
}
