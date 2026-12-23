// Pico thermometer: reads the chip's own temperature sensor, blinks faster as it warms up,
// and prints the reading (serial). Hold it in your hand and watch it climb.
void setup() {
  Serial.begin(115200);
  pinMode(LED_BUILTIN, OUTPUT);
}

void loop() {
  float c = analogReadTemp();
  Serial.printf("Chip temperature: %.1f C\n", c);
  int ms = constrain(int(1200 - (c - 20) * 60), 100, 1200);
  digitalWrite(LED_BUILTIN, HIGH);
  delay(80);
  digitalWrite(LED_BUILTIN, LOW);
  delay(ms);
}
