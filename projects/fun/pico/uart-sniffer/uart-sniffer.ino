// Serial sniffer: listens to the serial (UART) wires inside one of your own gadgets, like a
// router's debug port, a 3D printer or a smart plug, and shows what it says. Two inputs, so you
// can hear both directions. It only listens: it never sends anything to the gadget.
// Results appear in a serial monitor (115200). Type a speed (9600, 57600, 115200...) and press
// Enter to change the gadget's speed; it starts at 115200.
// Only 3.3 V signals: 5 V gadgets need a level shifter or a voltage divider.
const int RX_A_PIN = 1;  // UART0 RX
const int RX_B_PIN = 5;  // UART1 RX
long baud = 115200;

void start() {
  Serial1.end();
  Serial2.end();
  Serial1.setRX(RX_A_PIN);
  Serial2.setRX(RX_B_PIN);
  Serial1.begin(baud);
  Serial2.begin(baud);
  Serial.printf("Listening at %ld baud on GP%d (A) and GP%d (B).\n", baud, RX_A_PIN, RX_B_PIN);
}

void relay(HardwareSerial &port, const char *tag, String &line) {
  while (port.available()) {
    char c = port.read();
    if (c == '\n' || line.length() > 200) {
      Serial.printf("%s> %s\n", tag, line.c_str());
      line = "";
    } else if (c >= 32 && c < 127) {
      line += c;
    } else if (c != '\r') {
      char hex[6];
      snprintf(hex, sizeof hex, "<%02X>", (uint8_t)c);
      line += hex;
    }
  }
}

String a, b;

void setup() {
  Serial.begin(115200);
  delay(1500);
  start();
}

void loop() {
  if (Serial.available()) {
    long v = Serial.readStringUntil('\n').toInt();
    if (v >= 300 && v <= 3000000) {
      baud = v;
      start();
    }
  }
  relay(Serial1, "A", a);
  relay(Serial2, "B", b);
}
