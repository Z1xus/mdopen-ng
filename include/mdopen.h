#pragma once
#include <stdbool.h>

#ifdef __cplusplus
extern "C" {
#endif

char *mdopen_render(const char *markdown, bool full_page);
void mdopen_free(char *html);

#ifdef __cplusplus
}
#endif
