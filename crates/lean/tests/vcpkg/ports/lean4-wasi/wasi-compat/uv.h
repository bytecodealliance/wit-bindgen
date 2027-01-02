#pragma once
#include <errno.h>
#include <stdint.h>
#include <stddef.h>
#include <string.h>
#include <sys/stat.h>
#include <unistd.h>
#define UV_VERSION_HEX 0x012c00
#define UV_E2BIG (-E2BIG)
#define UV_EACCES (-EACCES)
#define UV_EADDRINUSE (-EADDRINUSE)
#define UV_EADDRNOTAVAIL (-EADDRNOTAVAIL)
#define UV_EAFNOSUPPORT (-EAFNOSUPPORT)
#define UV_EAGAIN (-EAGAIN)
#define UV_EBADF (-EBADF)
#define UV_EBUSY (-EBUSY)
#define UV_ECONNABORTED (-ECONNABORTED)
#define UV_ECONNREFUSED (-ECONNREFUSED)
#define UV_ECONNRESET (-ECONNRESET)
#define UV_EDESTADDRREQ (-EDESTADDRREQ)
#define UV_EEXIST (-EEXIST)
#define UV_EFAULT (-EFAULT)
#define UV_EFBIG (-EFBIG)
#define UV_EHOSTUNREACH (-EHOSTUNREACH)
#define UV_EILSEQ (-EILSEQ)
#define UV_EINTR (-EINTR)
#define UV_EINVAL (-EINVAL)
#define UV_EIO (-EIO)
#define UV_EISCONN (-EISCONN)
#define UV_EISDIR (-EISDIR)
#define UV_ELOOP (-ELOOP)
#define UV_EMFILE (-EMFILE)
#define UV_EMLINK (-EMLINK)
#define UV_EMSGSIZE (-EMSGSIZE)
#define UV_ENAMETOOLONG (-ENAMETOOLONG)
#define UV_ENETDOWN (-ENETDOWN)
#define UV_ENETUNREACH (-ENETUNREACH)
#define UV_ENFILE (-ENFILE)
#define UV_ENOBUFS (-ENOBUFS)
#define UV_ENODEV (-ENODEV)
#define UV_ENOENT (-ENOENT)
#define UV_ENOMEM (-ENOMEM)
#define UV_ENOPROTOOPT (-ENOPROTOOPT)
#define UV_ENOSPC (-ENOSPC)
#define UV_ENOSYS (-ENOSYS)
#define UV_ENOTCONN (-ENOTCONN)
#define UV_ENOTDIR (-ENOTDIR)
#define UV_ENOTEMPTY (-ENOTEMPTY)
#define UV_ENOTSOCK (-ENOTSOCK)
#define UV_ENOTSUP (-EOPNOTSUPP)
#define UV_ENOTTY (-ENOTTY)
#define UV_ENXIO (-ENXIO)
#define UV_EPERM (-EPERM)
#define UV_EPIPE (-EPIPE)
#define UV_EPROTO (-EPROTO)
#define UV_EPROTONOSUPPORT (-EPROTONOSUPPORT)
#define UV_EPROTOTYPE (-EPROTOTYPE)
#define UV_ERANGE (-ERANGE)
#define UV_EROFS (-EROFS)
#define UV_ESPIPE (-ESPIPE)
#define UV_ESRCH (-ESRCH)
#define UV_ETIMEDOUT (-ETIMEDOUT)
#define UV_ETXTBSY (-ETXTBSY)
#define UV_EXDEV (-EXDEV)
typedef struct timespec uv_timespec_t;
typedef struct stat uv_stat_t;
typedef struct { uv_stat_t statbuf; int result; const char *path; } uv_fs_t;
static inline const char *uv_strerror(int e) { return strerror(-e); }
static inline int uv_translate_sys_error(int e) { return -e; }
static inline void uv_fs_req_cleanup(uv_fs_t *) {}
static inline int uv_fs_stat(void *, uv_fs_t *r, const char *p, void *) { int s=stat(p,&r->statbuf); return s<0 ? -errno : s; }
static inline int uv_fs_lstat(void *, uv_fs_t *r, const char *p, void *) { int s=lstat(p,&r->statbuf); return s<0 ? -errno : s; }
static inline int uv_fs_link(void *, uv_fs_t *, const char *a, const char *b, void *) { int s=link(a,b); return s<0 ? -errno : s; }
static inline int uv_fs_unlink(void *, uv_fs_t *, const char *p, void *) { int s=unlink(p); return s<0 ? -errno : s; }
static inline int uv_os_tmpdir(char *, size_t *) { return UV_ENOSYS; }
static inline int uv_fs_mkstemp(void *, uv_fs_t *, const char *, void *) { return UV_ENOSYS; }
static inline int uv_fs_mkdtemp(void *, uv_fs_t *, const char *, void *) { return UV_ENOSYS; }
