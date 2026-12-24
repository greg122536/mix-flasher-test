// Look at YOUR OWN Wi-Fi network in Wireshark. The board joins your network with its password,
// then records only the traffic of the access point it joined and sends it to capture.py, which
// writes a .pcap file. Use it only on a network that is yours.
//
// What's recorded: beacons and other management messages in full; for data messages only the
// header (who, when, how big, how strong), never the contents. Nothing is ever sent to anyone's
// devices, and the password is kept in memory only (gone when unplugged).
//
// Parts: none. On this computer:  python3 capture.py   (921600 baud; it asks for the name and
// password, then writes capture.pcap). Stop with Ctrl+C. Only 2.4 GHz networks.
#include <WiFi.h>
#include <esp_wifi.h>
#include "board_light.h"
#include "link.h"

const int SLOTS = 24, SNAP = 400;
struct Packet { uint32_t us; uint16_t len, kept; uint8_t data[SNAP]; };
Packet ring[SLOTS];
volatile int head = 0, tail = 0;
volatile uint32_t dropped = 0;
uint8_t ap[6];
bool capturing = false;

void onPacket(void *buf, wifi_promiscuous_pkt_type_t type) {
  if (type != WIFI_PKT_MGMT && type != WIFI_PKT_DATA) return;
  const wifi_promiscuous_pkt_t *p = (const wifi_promiscuous_pkt_t *)buf;
  int len = p->rx_ctrl.sig_len - 4;  // without the checksum
  if (len < 24) return;
  const uint8_t *d = p->payload;
  // Only frames from, to or about your own access point.
  if (memcmp(d + 4, ap, 6) && memcmp(d + 10, ap, 6) && memcmp(d + 16, ap, 6)) return;
  int keep = min(len, SNAP);
  if (type == WIFI_PKT_DATA) {
    int header = 24;
    if ((d[1] & 3) == 3) header += 6;
    if (d[0] & 0x80) header += 2;  // QoS
    keep = min(len, header);
  }
  int next = (head + 1) % SLOTS;
  if (next == tail) {
    dropped++;
    return;
  }
  ring[head].us = p->rx_ctrl.timestamp;
  ring[head].len = len;
  ring[head].kept = keep;
  memcpy(ring[head].data, d, keep);
  head = next;
}

void startCapture(const String &name, const String &password) {
  out.printf("Joining %s...\n", name.c_str());
  WiFi.mode(WIFI_STA);
  WiFi.begin(name.c_str(), password.c_str());
  unsigned long t = millis();
  while (WiFi.status() != WL_CONNECTED && millis() - t < 20000) delay(200);
  if (WiFi.status() != WL_CONNECTED || password.length() < 8) {
    out.println("Couldn't join: check the name and password. (Open networks aren't captured.)");
    WiFi.disconnect();
    return;
  }
  memcpy(ap, WiFi.BSSID(), 6);
  WiFi.setSleep(false);
  head = tail = 0;
  out.printf("Joined on channel %d. Capturing your access point only.\n", WiFi.channel());
  linkPort->flush();
  delay(100);
  wifi_promiscuous_filter_t filter = { .filter_mask = WIFI_PROMIS_FILTER_MASK_MGMT | WIFI_PROMIS_FILTER_MASK_DATA };
  esp_wifi_set_promiscuous_filter(&filter);
  esp_wifi_set_promiscuous_rx_cb(onPacket);
  esp_wifi_set_promiscuous(true);
  capturing = true;
  light(0, 0, 80);
}

void stopCapture() {
  if (!capturing) return;
  esp_wifi_set_promiscuous(false);
  WiFi.disconnect();
  capturing = false;
  light(0, 30, 0);
  out.println("\nStopped.");
}

void setup() {
  linkBegin(921600);
  lightBegin();
  light(0, 30, 0);
}

void loop() {
  static String name;
  String line = linkLine();
  if (line.startsWith("name ")) name = line.substring(5);
  else if (line.startsWith("password ") && name.length() && !capturing) startCapture(name, line.substring(9));
  else if (line == "stop") stopCapture();
  while (capturing && tail != head) {
    const Packet &p = ring[tail];
    uint8_t h[12] = { 'M', 'F', 'P', 'K' };
    memcpy(h + 4, &p.us, 4);
    memcpy(h + 8, &p.len, 2);
    memcpy(h + 10, &p.kept, 2);
    linkPort->write(h, sizeof h);
    linkPort->write(p.data, p.kept);
    tail = (tail + 1) % SLOTS;
  }
}
