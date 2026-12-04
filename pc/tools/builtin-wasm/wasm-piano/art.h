#ifndef HACHI_EXAMPLE_ART_H
#define HACHI_EXAMPLE_ART_H
#include "hachi.h"
#include "app_art.h"

typedef struct {
    const uint8_t *data;
    unsigned size;
} art_t;

#define ART_DATA(name) {art_##name, sizeof(art_##name)}
#define ART(name, x, y) draw_##name((x)*2,(y)*2)

static inline void art_draw(art_t asset, int x, int y, int width, int height) {
    hachi_sprite((x)*2, (y)*2, width, height, asset.data, asset.size);
}
#endif
