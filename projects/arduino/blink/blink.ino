// Blink: the built-in LED (pin 13 on an Uno) turns on and off once a second.
// Nothing to wire. A good first test that the board, cable and upload all work.

void setup() {
  pinMode(LED_BUILTIN, OUTPUT);
}

void loop() {
  digitalWrite(LED_BUILTIN, HIGH);
  delay(500);
  digitalWrite(LED_BUILTIN, LOW);
  delay(500);
}
