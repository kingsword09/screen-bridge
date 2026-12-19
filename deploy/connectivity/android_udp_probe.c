/* Temporary ADB-shell helper. Addresses/ports stay in memory; stdout is machine-readable only. */
#include <arpa/inet.h>
#include <errno.h>
#include <stdbool.h>
#include <stdio.h>
#include <string.h>
#include <sys/socket.h>
#include <sys/time.h>
#include <unistd.h>

static const char FORWARD[] = "screenbridge synthetic android to mac";
static const char FORWARD_REPLY[] = "screenbridge synthetic mac forward reply";
static const char REVERSE[] = "screenbridge synthetic mac to android";
static const char REVERSE_REPLY[] = "screenbridge synthetic android reverse reply";

static bool send_fixed(int descriptor, const struct sockaddr_in *peer, const char *payload) {
    size_t length = strlen(payload);
    return sendto(descriptor, payload, length, 0, (const struct sockaddr *)peer, sizeof(*peer)) == (ssize_t)length;
}

struct received {
    bool seen;
    bool source_matches;
    bool payload_matches;
    const char *status;
};

static struct received receive_fixed(int descriptor, const struct sockaddr_in *peer, const char *payload) {
    char bytes[128];
    struct sockaddr_in source = {0};
    socklen_t source_length = sizeof(source);
    ssize_t length = recvfrom(descriptor, bytes, sizeof(bytes), 0, (struct sockaddr *)&source, &source_length);
    if (length < 0) return (struct received){false, false, false,
        errno == EAGAIN || errno == EWOULDBLOCK ? "receive_timeout" : "receive_failed"};
    bool source_matches = source.sin_family == AF_INET && source.sin_addr.s_addr == peer->sin_addr.s_addr && source.sin_port == peer->sin_port;
    bool payload_matches = length == (ssize_t)strlen(payload) && memcmp(bytes, payload, (size_t)length) == 0;
    return (struct received){true, source_matches, payload_matches,
        !source_matches ? "source_tuple_mismatch" : !payload_matches ? "payload_mismatch" : "verified"};
}

static void report_stage(const char *stage, bool sent, struct received value) {
    printf("{\"stage\":\"%s\",\"send_succeeded\":%s,\"receive_seen\":%s,\"source_matches\":%s,\"payload_matches\":%s,\"receive_status\":\"%s\"}\n",
        stage, sent ? "true" : "false", value.seen ? "true" : "false",
        value.source_matches ? "true" : "false", value.payload_matches ? "true" : "false", value.status);
    fflush(stdout);
}

int main(void) {
    char line[160], local_ip[INET_ADDRSTRLEN], peer_ip[INET_ADDRSTRLEN];
    unsigned int peer_port = 0;
    if (!fgets(line, sizeof(line), stdin) ||
        sscanf(line, "%15s %15s %u", local_ip, peer_ip, &peer_port) != 3 ||
        peer_port == 0 || peer_port > 65535) return 2;
    struct sockaddr_in local = {.sin_family = AF_INET, .sin_port = 0};
    struct sockaddr_in peer = {.sin_family = AF_INET, .sin_port = htons((unsigned short)peer_port)};
    if (inet_pton(AF_INET, local_ip, &local.sin_addr) != 1 || inet_pton(AF_INET, peer_ip, &peer.sin_addr) != 1) return 2;
    int descriptor = socket(AF_INET, SOCK_DGRAM, 0);
    if (descriptor < 0) return 3;
    struct timeval timeout = {.tv_sec = 4, .tv_usec = 0};
    if (setsockopt(descriptor, SOL_SOCKET, SO_RCVTIMEO, &timeout, sizeof(timeout)) != 0 ||
        bind(descriptor, (const struct sockaddr *)&local, sizeof(local)) != 0) { close(descriptor); return 3; }
    socklen_t local_length = sizeof(local);
    if (getsockname(descriptor, (struct sockaddr *)&local, &local_length) != 0) { close(descriptor); return 3; }
    /* This first report is consumed privately by the runner, never copied to final evidence. */
    printf("{\"ready\":true,\"port\":%u,\"pid\":%d}\n", ntohs(local.sin_port), getpid());
    fflush(stdout);
    if (!fgets(line, sizeof(line), stdin) || strcmp(line, "forward\n") != 0) { close(descriptor); return 4; }
    bool forward_sent = send_fixed(descriptor, &peer, FORWARD);
    struct received forward_received = receive_fixed(descriptor, &peer, FORWARD_REPLY);
    report_stage("android_to_mac_echo", forward_sent, forward_received);
    if (!fgets(line, sizeof(line), stdin) || strcmp(line, "reverse\n") != 0) { close(descriptor); return 4; }
    struct received reverse_received = receive_fixed(descriptor, &peer, REVERSE);
    bool reverse_sent = reverse_received.seen && reverse_received.source_matches && reverse_received.payload_matches && send_fixed(descriptor, &peer, REVERSE_REPLY);
    report_stage("mac_to_android_echo", reverse_sent, reverse_received);
    close(descriptor);
    return forward_sent && forward_received.seen && forward_received.source_matches && forward_received.payload_matches && reverse_sent ? 0 : 1;
}
