# Aurex memory lights driver

A small Windows driver that lights ENE ("Aura compatible") memory sticks on AMD boards.
**It has never been loaded.** Its rules are tested against an imitation of the hardware, and the
finished file is checked, but nothing has run inside Windows yet. Aurex can't light memory until this
driver is signed and connected.

## What it can and can't do

A program can ask two things (`core/src/request.rs`):

| Request | In | Out |
| --- | --- | --- |
| `FIND` | nothing | the sticks: address and number of lights |
| `SHOW` | a stick's place in that answer, and its colors | nothing |

There is no request with a bus address, a register, a port or a memory address in it. The driver itself:

- only reaches SMBus addresses 0x70-0x77. The memory's settings (SPD, 0x50-0x57) and power chips
  (0x48-0x4F) can't be expressed in its code,
- only writes to a controller that answered like an ENE one and has the tested model name,
- only writes the registers for live colors, never the command that saves them to the stick,
- only starts on the AMD SMBus controller 1022:790B, revision 0x51 or later, at its usual ports (0x0B00),
- can only be opened by the system and by elevated administrators, one program at a time. This is
  checked by the device's access list and again when it is opened,
- doesn't link if the compiler finds any code in it that could panic, because a panic stops the computer.

A program that uses it must hold the mutex `Global\Access_SMBUS.HTP.Method` during a request, like
other hardware tools, so that two of them never talk on the bus at once.

The access rules answer what went wrong in SignalRGB's driver
([VU#380058](https://www.kb.cert.org/vuls/id/380058)): any user could open it and reach PCI
configuration, and an empty request crashed Windows.

## Build

```powershell
powershell -ExecutionPolicy Bypass -File driver\build.ps1
```

This needs Rust and the Visual Studio C++ build tools, but not the Windows Driver Kit. It runs the
tests, makes `driver\target\release\aurex-lights.sys` and checks that file. It loads nothing.

- `core`: every decision, as safe Rust that runs in normal tests.
- `sys`: the part that talks to Windows.

## Before anyone can use it

Windows only loads a driver that Microsoft signed. As of December 2026:

- The [Hardware Program](https://learn.microsoft.com/en-us/windows-hardware/drivers/dashboard/hardware-program-register)
  asks for company details, someone who may sign for the company, and an EV certificate.
- The simple way, attestation signing,
  [is for testing only from the second half of 2027](https://techcommunity.microsoft.com/blog/hardware-dev-center/driver-certification-requirements-are-changing-attestation-signing-for-testing-w/4583417).
  Drivers for the public must then pass Microsoft's Hardware Lab Kit tests. Drivers signed before that stay valid.
- Those tests include a [CodeQL check](https://learn.microsoft.com/en-us/windows-hardware/drivers/devtest/static-tools-and-codeql)
  that is only described for C and C++. Whether a Rust driver can pass is an open question.

The planned route, cheapest step first:

1. A registered company. Microsoft's form is written for companies, and a
   [sole proprietor reported being refused](https://learn.microsoft.com/en-us/answers/questions/4371800/registration-blocked-for-hardware-developer-progra)
   without a reason. In Indonesia a one-person company (PT Perorangan) is a legal entity.
2. The Hardware Program sign-up, up to the point where it asks for the certificate. That refusal came
   before this point, so nothing is bought until Microsoft has let the company through.
3. An EV certificate, roughly $250-360 a year plus a hardware token or cloud signing. SSL.com asks for
   [extra documents](https://www.ssl.com/faqs/what-are-the-requirements-for-ssl-com-ev-certificates/)
   when a company is less than a year old.
4. Attestation signing for the first tests, then the Hardware Lab Kit tests for the public driver.
   Microsoft moves existing partners' drivers without hardware to those tests by the first half of 2028.

Still to do: a first run on a test computer with Driver Verifier on, sleep and resume, and then
the part of Aurex that uses it. Only administrators can open the driver and Aurex runs without those
rights, so that part has to be a small helper or service of its own.

## License

GNU General Public License, version 3, like the rest of Aurex.
