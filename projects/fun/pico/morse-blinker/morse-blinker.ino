// Morse code blinker: type a message in a serial monitor (for example: arduino-cli monitor -p /dev/ttyACM0) and the LED blinks it.
#include <Arduino.h>
const char *const CODES[26] = {".-", "-...", "-.-.", "-..", ".", "..-.", "--.", "....", "..", ".---",
  "-.-", ".-..", "--", "-.", "---", ".--.", "--.-", ".-.", "...", "-", "..-", "...-", ".--", "-..-", "-.--", "--.."};
const char *const DIGITS[10] = {"-----", ".----", "..---", "...--", "....-", ".....", "-....", "--...", "---..", "----."};
const int UNIT = 120;

void signal(const char *code) {
  for (const char *c = code; *c; c++) {
    digitalWrite(LED_BUILTIN, HIGH);
    delay(*c == '.' ? UNIT : UNIT * 3);
    digitalWrite(LED_BUILTIN, LOW);
    delay(UNIT);
  }
  delay(UNIT * 2);
}

void setup() {
  Serial.begin(115200);
  pinMode(LED_BUILTIN, OUTPUT);
}

void loop() {
  if (!Serial.available()) return;
  String msg = Serial.readStringUntil('\n');
  msg.toUpperCase();
  Serial.print("Sending: ");
  Serial.println(msg);
  for (char ch : msg) {
    if (ch >= 'A' && ch <= 'Z') signal(CODES[ch - 'A']);
    else if (ch >= '0' && ch <= '9') signal(DIGITS[ch - '0']);
    else if (ch == ' ') delay(UNIT * 4);
  }
  Serial.println("Done.");
}
