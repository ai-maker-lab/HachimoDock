/* X25519 + HKDF-SHA256 + AES-256-GCM for short peer messages.
 * The independent relay bearer and private scalar share one protected record.
 * Its internal name cannot be addressed by guest credential operations. */
#include "bootloader_random.h"
#include "esp_random.h"
#include "mbedtls/hmac_drbg.h"
#include "mbedtls/base64.h"
#include "mbedtls/ecdh.h"
#include "mbedtls/gcm.h"
#include "mbedtls/md.h"
#include "mbedtls/platform_util.h"

#define BOX_MAX_PLAIN 256
#define BOX_MAX_PACKET (1 + 12 + BOX_MAX_PLAIN + 16)

/* Seed while app_main still owns the hardware entropy source. The P4 radio
 * lives on another chip. Later sampling alone need not provide fresh entropy. */
static mbedtls_hmac_drbg_context box_drbg;
static bool box_rng_ready;
void pet_net_device_seed(void) {
  uint8_t seed[48];
  bootloader_random_enable();
  esp_fill_random(seed, sizeof seed);
  bootloader_random_disable();
  mbedtls_hmac_drbg_init(&box_drbg);
  box_rng_ready = mbedtls_hmac_drbg_seed_buf(&box_drbg,
      mbedtls_md_info_from_type(MBEDTLS_MD_SHA256), seed, sizeof seed) == 0;
  mbedtls_platform_zeroize(seed, sizeof seed);
}

static int box_rng(void *unused, unsigned char *dst, size_t length) {
  (void)unused;
  static pthread_mutex_t rng_lock = PTHREAD_MUTEX_INITIALIZER;
  pthread_mutex_lock(&rng_lock);
  int result = box_rng_ready ? mbedtls_hmac_drbg_random(&box_drbg, dst, length) : -1;
  pthread_mutex_unlock(&rng_lock);
  return result;
}

static int box_identity(const pet_net_job_t *j, const char *origin, bool create,
                        uint8_t identity[64]) {
  uint8_t *stored = NULL;
  size_t size = 0;
  int status = job_credential_get(j, "!box", origin, &stored, &size);
  if (status == 404 && create) {
    unsigned char encoded[89];
    size_t used = 0;
    if (box_rng(NULL, identity, 64)) return PET_NET_STORAGE;
    identity[0] &= 248;
    identity[31] = (identity[31] & 127) | 64;
    if (mbedtls_base64_encode(encoded, sizeof encoded, &used, identity, 64))
      return PET_NET_STORAGE;
    status = credential_change(j, "!box", (char *)encoded, origin);
    mbedtls_platform_zeroize(encoded, sizeof encoded);
    return status == 204 ? 200 : status;
  }
  if (status == 200) {
    size_t decoded = 0;
    if (mbedtls_base64_decode(identity, 64, &decoded, stored, size) || decoded != 64)
      status = PET_NET_STORAGE;
  }
  pet_net_zero_free(stored, size + 1);
  return status;
}

static int box_bearer(const pet_net_job_t *j, const char *target, uint8_t **out, size_t *size) {
  char origin[104];
  const char *host_name = !strncmp(target, "https://", 8) ? target + 8 :
                          !strncmp(target, "wss://", 6) ? target + 6 : NULL;
  if (!host_name || snprintf(origin, sizeof origin, "https://%s", host_name) >= (int)sizeof origin)
    return PET_NET_DENIED;
  uint8_t identity[64];
  int status = box_identity(j, origin, false, identity);
  if (status == 200) {
    static const char hex[] = "0123456789abcdef";
    *out = pet_net_alloc(65);
    if (*out) {
      for (unsigned i = 0; i < 32; ++i) {
        (*out)[2*i] = hex[identity[i+32] >> 4];
        (*out)[2*i+1] = hex[identity[i+32] & 15];
      }
      (*out)[64] = 0;
      *size = 64;
    } else status = PET_NET_BUSY;
  }
  mbedtls_platform_zeroize(identity, sizeof identity);
  return status;
}

static int box_x25519(const uint8_t private_key[32], const uint8_t peer_key[32],
                      uint8_t result[32]) {
  mbedtls_ecp_group group;
  mbedtls_ecp_point peer;
  mbedtls_mpi scalar, shared;
  mbedtls_ecp_group_init(&group);
  mbedtls_ecp_point_init(&peer);
  mbedtls_mpi_init(&scalar);
  mbedtls_mpi_init(&shared);
  int err = mbedtls_ecp_group_load(&group, MBEDTLS_ECP_DP_CURVE25519);
  if (!err) err = mbedtls_mpi_read_binary_le(&scalar, private_key, 32);
  if (!err) err = mbedtls_ecp_point_read_binary(&group, &peer, peer_key, 32);
  if (!err) err = mbedtls_ecdh_compute_shared(&group, &shared, &peer, &scalar, box_rng, NULL);
  if (!err && mbedtls_mpi_cmp_int(&shared, 0) == 0) err = -1;
  if (!err) err = mbedtls_mpi_write_binary_le(&shared, result, 32);
  mbedtls_mpi_free(&shared);
  mbedtls_mpi_free(&scalar);
  mbedtls_ecp_point_free(&peer);
  mbedtls_ecp_group_free(&group);
  return err;
}

static int box_base64_result(const uint8_t *src, size_t count, uint8_t **out, size_t *bytes) {
  size_t capacity = 4 * ((count + 2) / 3) + 1;
  uint8_t *p = pet_net_alloc(capacity);
  if (!p) return PET_NET_BUSY;
  if (mbedtls_base64_encode(p, capacity, bytes, src, count)) {
    pet_net_zero_free(p, capacity);
    return PET_NET_INVALID;
  }
  *out = p;
  return 200;
}

static bool box_id_bytes(const char *s, uint8_t out[16]) {
  if (!s || strlen(s) != 32) return false;
  const char alphabet[] = "0123456789abcdef";
  for (unsigned i = 0; i < 16; ++i) {
    const char *a = strchr(alphabet, s[2*i]), *b = strchr(alphabet, s[2*i+1]);
    if (!a || !b) return false;
    out[i] = (uint8_t)(((a - alphabet) << 4) | (b - alphabet));
  }
  return true;
}

static int box_request(const pet_net_job_t *j, const cJSON *r, uint8_t **out, size_t *bytes) {
  const char *op = field(r, "op"), *origin = field(r, "origin");
  bool public_only = !strcmp(op, "box.public"), seal = !strcmp(op, "box.seal");
  uint8_t identity[64], peer[32] = {9}, shared[32], prk[32], key[32], aad[32];
  uint8_t packet[BOX_MAX_PACKET], plain[BOX_MAX_PLAIN];
  size_t length = 0;
  mbedtls_gcm_context gcm;
  mbedtls_gcm_init(&gcm);
  int status = box_identity(j, origin, public_only, identity);
  if (!strcmp(op, "box.erase")) {
    /* Only the origin that owns the identity may remove it. */
    if (status == 200) status = credential_change(j, "!box", NULL, origin);
    if (status == 404) status = 204;
    goto done;
  }
  if (status != 200) goto done;
  status = PET_NET_INVALID;
  if (!public_only) {
    const char *peer_b64 = field(r, "peerKey");
    if (mbedtls_base64_decode(peer, sizeof peer, &length, (const unsigned char *)peer_b64,
                              strlen(peer_b64)) || length != sizeof peer ||
        !box_id_bytes(field(r, "pair"), aad) || !box_id_bytes(field(r, "id"), aad + 16)) goto done;
  }
  if (box_x25519(identity, peer, shared)) goto done;
  if (public_only) {
    status = box_base64_result(shared, 32, out, bytes);
    goto done;
  }
  /* RFC 5869 single SHA-256 block, including the expand counter. */
  static const uint8_t info[] = "hachidock-box-aesgcm-v1\x01";
  const mbedtls_md_info_t *md = mbedtls_md_info_from_type(MBEDTLS_MD_SHA256);
  if (!md || mbedtls_md_hmac(md, aad, 16, shared, 32, prk) ||
      mbedtls_md_hmac(md, prk, 32, info, sizeof info - 1, key) ||
      mbedtls_gcm_setkey(&gcm, MBEDTLS_CIPHER_ID_AES, key, 256)) goto done;
  if (seal) {
    const char *text = field(r, "text");
    length = strlen(text);
    if (!length || length > sizeof plain) goto done;
    packet[0] = 1;
    if (box_rng(NULL, packet + 1, 12)) goto done;
    if (mbedtls_gcm_crypt_and_tag(&gcm, MBEDTLS_GCM_ENCRYPT, length, packet+1, 12,
          aad, sizeof aad, (const uint8_t *)text, packet+13, 16, packet+13+length)) goto done;
    status = box_base64_result(packet, 29 + length, out, bytes);
  } else {
    const char *b64 = field(r, "envelope");
    if (mbedtls_base64_decode(packet, sizeof packet, &length, (const uint8_t *)b64, strlen(b64)) ||
        length <= 29 || packet[0] != 1) goto done;
    length -= 29;
    if (mbedtls_gcm_auth_decrypt(&gcm, length, packet+1, 12, aad, sizeof aad,
          packet+13+length, 16, packet+13, plain)) goto done;
    *out = pet_net_alloc(length);
    if (!*out) { status = PET_NET_BUSY; goto done; }
    memcpy(*out, plain, length);
    *bytes = length;
    status = 200;
  }
done:
  mbedtls_gcm_free(&gcm);
  mbedtls_platform_zeroize(identity, sizeof identity);
  mbedtls_platform_zeroize(shared, sizeof shared);
  mbedtls_platform_zeroize(prk, sizeof prk);
  mbedtls_platform_zeroize(key, sizeof key);
  mbedtls_platform_zeroize(plain, sizeof plain);
  return status;
}
