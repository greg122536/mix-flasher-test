// Logic probe: touch the probe wire to a point in one of your own 5 V or 3.3 V circuits and it
// tells you if it's HIGH, LOW, floating, or pulsing (and roughly how fast). The Uno's own LED
// follows the signal. Results in a serial monitor (115200).
// Only low-voltage circuits (5 V or less). Never mains, never a car's ignition system.
const int PROBE_PIN = A0;

void setup() {
  Serial.begin(115200);
  pinMode(LED_BUILTIN, OUTPUT);  // built-in LED
}

void loop() {
  // Count changes for a quarter of a second.
  pinMode(PROBE_PIN, INPUT);
  unsigned long start = millis();
  int last = digitalRead(PROBE_PIN), edges = 0, highs = 0, samples = 0;
  while (millis() - start < 250) {
    int v = digitalRead(PROBE_PIN);
    if (v != last) edges++;
    last = v;
    highs += v;
    samples++;
  }
  // Floating test: a weak pull-up and the reading jumps to HIGH; then a check of the voltage.
  int volts_raw = analogRead(PROBE_PIN);
  pinMode(PROBE_PIN, INPUT_PULLUP);
  delay(2);
  int pulled = analogRead(PROBE_PIN);
  pinMode(PROBE_PIN, INPUT);
  float volts = volts_raw * 5.0 / 1023.0;
  digitalWrite(LED_BUILTIN, last);
  Serial.print(volts, 2);
  Serial.print(" V  ");
  if (edges > 2) {
    Serial.print("PULSING about ");
    Serial.print(edges * 2);
    Serial.print(" Hz, high ");
    Serial.print(100L * highs / samples);
    Serial.println("% of the time");
  } else if (volts_raw < 150 && pulled > 900) {
    Serial.println("FLOATING (not connected to anything that drives it)");
  } else if (volts > 2.5) {
    Serial.println(volts < 3.6 ? "HIGH (3.3 V logic)" : "HIGH (5 V logic)");
  } else if (volts < 0.8) {
    Serial.println("LOW");
  } else {
    Serial.println("in between: not a clean logic level");
  }
  delay(250);
}
