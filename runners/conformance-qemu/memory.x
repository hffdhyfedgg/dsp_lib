/* Карта памяти QEMU `mps2-an386` (ARM Cortex-M4F, ARMv7E-M).
 * Для `lm3s6965evb` уменьшите FLASH до 256K и RAM до 64K. */
MEMORY
{
  FLASH : ORIGIN = 0x00000000, LENGTH = 4M
  RAM   : ORIGIN = 0x20000000, LENGTH = 4M
}
