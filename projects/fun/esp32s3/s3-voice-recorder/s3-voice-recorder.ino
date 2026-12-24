// Voice recorder for the ESP32-S3: press BOOT to start, press BOOT again to stop.
//
// With a microSD card: each recording is saved as /rec001.wav, /rec002.wav and so on.
// Without a card: the recording is kept in the board's extra memory (PSRAM, about 2 minutes)
// and then sent to this computer, where listen.py saves it (run: python3 listen.py).
//
// Parts: INMP441 microphone, optionally a microSD card module (3.3 V) and card (FAT32).
// Microphone:  VDD -> 3V3, GND -> GND, L/R -> GND, SCK -> GPIO 4, WS -> GPIO 5, SD -> GPIO 6
// Card module: VCC -> 3V3, GND -> GND, CS -> GPIO 10, MOSI -> GPIO 11, SCK -> GPIO 12,
//              MISO -> GPIO 13
// Messages: serial monitor or listen.py, 921600 baud. The PSRAM setting is for boards with
// 8 MB of it (the usual N8R8 / N16R8 DevKits).
#include <SPI.h>
#include <SD.h>
#include "board_light.h"
#include "mic.h"
#include "audiolink.h"

const int SD_CS = 10, SD_MOSI = 11, SD_SCK = 12, SD_MISO = 13;
const size_t MEMORY_SECONDS = 120;

bool card = false;
bool recording = false;
File file;
uint32_t dataBytes = 0;
int16_t *memory = nullptr;
size_t memorySamples = 0, memorySize = 0;

void writeHeader(uint32_t bytes) {
  uint8_t h[44] = { 'R', 'I', 'F', 'F', 0, 0, 0, 0, 'W', 'A', 'V', 'E', 'f', 'm', 't', ' ',
                    16, 0, 0, 0, 1, 0, 1, 0, 0, 0, 0, 0, 0, 0, 0, 0, 2, 0, 16, 0,
                    'd', 'a', 't', 'a', 0, 0, 0, 0 };
  uint32_t riff = bytes + 36, rate = MIC_RATE, perSecond = MIC_RATE * 2;
  memcpy(h + 4, &riff, 4);
  memcpy(h + 24, &rate, 4);
  memcpy(h + 28, &perSecond, 4);
  memcpy(h + 40, &bytes, 4);
  file.seek(0);
  file.write(h, sizeof h);
}

void start() {
  if (card) {
    char name[20];
    int n = 1;
    do snprintf(name, sizeof name, "/rec%03d.wav", n++);
    while (SD.exists(name) && n < 1000);
    file = SD.open(name, FILE_WRITE);
    if (!file) {
      out.println("Couldn't write to the card. Is it FAT32 and not full?");
      return;
    }
    dataBytes = 0;
    writeHeader(0);
    out.printf("Recording to %s. Press BOOT to stop.\n", name);
  } else {
    if (!memory) {
      out.println("No card, and no extra memory on this board: nothing to record into.");
      return;
    }
    memorySamples = 0;
    out.println("Recording into memory. Press BOOT to stop.");
  }
  recording = true;
  light(80, 0, 0);
}

void stop() {
  recording = false;
  light(0, 0, 80);
  if (card) {
    writeHeader(dataBytes);
    file.close();
    out.printf("Saved %.1f seconds.\n", dataBytes / (2.0 * MIC_RATE));
  } else {
    out.printf("Sending %.1f seconds to this computer (listen.py saves it).\n", memorySamples / (float)MIC_RATE);
    delay(100);
    for (size_t i = 0; i < memorySamples; i += 512) sendAudio(memory + i, min((size_t)512, memorySamples - i));
    sendAudio(nullptr, 0);
    linkPort->flush();
    out.println("\nSent.");
  }
  light(0, 30, 0);
}

void setup() {
  linkBegin(921600);
  lightBegin();
  pinMode(0, INPUT_PULLUP);
  SPI.begin(SD_SCK, SD_MISO, SD_MOSI, SD_CS);
  card = SD.begin(SD_CS);
  if (psramFound()) {
    memorySize = MEMORY_SECONDS * MIC_RATE;
    memory = (int16_t *)ps_malloc(memorySize * 2);
  }
  if (!micBegin()) out.println("The microphone didn't start. Check the wiring.");
  delay(500);
  out.println(card ? "Card found. Press BOOT to record." : "No card. Press BOOT to record into memory.");
  light(0, 30, 0);
}

void loop() {
  linkLine();  // listen.py says hello, so the sound goes to the socket it's on
  if (bootPressed()) {
    if (recording) stop();
    else start();
  }
  int16_t block[256];
  size_t n = micRead(block, 256);
  if (!recording || n == 0) return;
  if (card) {
    if (file.write((const uint8_t *)block, n * 2) != n * 2) {
      out.println("The card is full or came loose.");
      stop();
    } else {
      dataBytes += n * 2;
    }
  } else if (memorySamples + n <= memorySize) {
    memcpy(memory + memorySamples, block, n * 2);
    memorySamples += n;
  } else {
    out.println("Memory is full.");
    stop();
  }
}
