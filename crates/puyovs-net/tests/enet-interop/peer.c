/*
 * C ENet 1.3.6 peer for the interop check in ../enet_interop.rs.
 *
 * It uses the Legacy wire setup from PVS_ENet/PVS_Client.cpp and
 * PVS_Server.cpp in the Legacy Source: 10 channels, no bandwidth limits,
 * no compression, no checksum, every packet reliable on channel 0 and
 * flushed straight away.
 *
 *   peer server <port>       listen on 127.0.0.1:<port>
 *   peer client <port>       connect to 127.0.0.1:<port>
 *
 * Once connected, it sends "hello from C" and a 4000-byte packet (bigger
 * than one MTU, so ENet fragments it). Each packet it receives must be
 * reliable and on channel 0; it echoes it back with "echo:" in front.
 * When the other side sends "bye", it disconnects. Exit code 0 only if it
 * saw "bye" after at least one other packet and the disconnect completed.
 */
#include <enet/enet.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

#define N_CHANNELS 10
#define BIG_LEN 4000

static void send_reliable(ENetHost *host, ENetPeer *peer, const void *data, size_t len)
{
    ENetPacket *packet = enet_packet_create(data, len, ENET_PACKET_FLAG_RELIABLE);
    enet_peer_send(peer, 0, packet);
    enet_host_flush(host);
}

int main(int argc, char **argv)
{
    if (argc != 3 || (strcmp(argv[1], "server") && strcmp(argv[1], "client"))) {
        fprintf(stderr, "usage: %s server|client <port>\n", argv[0]);
        return 2;
    }
    int is_server = strcmp(argv[1], "server") == 0;

    if (enet_initialize() != 0) {
        fprintf(stderr, "C: enet_initialize failed\n");
        return 1;
    }
    atexit(enet_deinitialize);

    ENetAddress address;
    enet_address_set_host(&address, "127.0.0.1");
    address.port = (enet_uint16)atoi(argv[2]);

    ENetHost *host = is_server
        ? enet_host_create(&address, 1, N_CHANNELS, 0, 0)
        : enet_host_create(NULL, 1, N_CHANNELS, 0, 0);
    if (!host) {
        fprintf(stderr, "C: enet_host_create failed\n");
        return 1;
    }
    if (!is_server && !enet_host_connect(host, &address, N_CHANNELS, 0)) {
        fprintf(stderr, "C: enet_host_connect failed\n");
        return 1;
    }
    if (is_server) {
        printf("C: listening\n");
        fflush(stdout);
    }

    int received = 0, saw_bye = 0;
    ENetEvent event;
    /* Give up after about 10 s of silence. */
    while (enet_host_service(host, &event, 10000) > 0) {
        switch (event.type) {
        case ENET_EVENT_TYPE_CONNECT: {
            printf("C: connected (peer channels %u)\n", (unsigned)event.peer->channelCount);
            if (event.peer->channelCount != N_CHANNELS) {
                fprintf(stderr, "C: expected %d channels\n", N_CHANNELS);
                return 1;
            }
            const char hello[] = "hello from C";
            send_reliable(host, event.peer, hello, sizeof hello - 1);
            unsigned char big[BIG_LEN];
            for (int i = 0; i < BIG_LEN; i++)
                big[i] = (unsigned char)(i * 7);
            send_reliable(host, event.peer, big, BIG_LEN);
            break;
        }
        case ENET_EVENT_TYPE_RECEIVE: {
            size_t len = event.packet->dataLength;
            printf("C: received %u bytes on channel %u\n", (unsigned)len, (unsigned)event.channelID);
            if (event.channelID != 0 || !(event.packet->flags & ENET_PACKET_FLAG_RELIABLE)) {
                fprintf(stderr, "C: packet was not reliable on channel 0\n");
                return 1;
            }
            if (len == 3 && memcmp(event.packet->data, "bye", 3) == 0) {
                saw_bye = 1;
                enet_peer_disconnect(event.peer, 0);
            } else {
                unsigned char *echo = malloc(len + 5);
                memcpy(echo, "echo:", 5);
                memcpy(echo + 5, event.packet->data, len);
                send_reliable(host, event.peer, echo, len + 5);
                free(echo);
                received++;
            }
            enet_packet_destroy(event.packet);
            break;
        }
        case ENET_EVENT_TYPE_DISCONNECT:
            printf("C: disconnected\n");
            enet_host_destroy(host);
            if (saw_bye && received > 0)
                return 0;
            fprintf(stderr, "C: disconnected early (received %d, bye %d)\n", received, saw_bye);
            return 1;
        default:
            break;
        }
        fflush(stdout);
    }
    fprintf(stderr, "C: timed out (received %d, bye %d)\n", received, saw_bye);
    return 1;
}
