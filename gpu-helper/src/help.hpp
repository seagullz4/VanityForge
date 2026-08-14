#ifndef HPP_HELP
#define HPP_HELP

#include <string>

const std::string g_strHelp = R"(
VanityForge GPU Helper

  --list-devices
      Print machine-readable OpenCL device records.

  --network <evm|tron|bitcoin|litecoin|dogecoin|solana>
  --prefix <pattern>
  --suffix <pattern>
  --device <index>
      Search one network on one selected OpenCL device.

  --benchmark --network <network> --duration <seconds>
      Measure the selected network algorithm.

  --mnemonic-batch
      Keep a local GPU session open. Read VANITY_BATCH frames containing
      standard-path private keys from stdin and return a matched batch index.

  -z, --publicKey <128 hex characters>
      Required by secp256k1 networks. Solana reads its 32-byte batch seed
      from stdin instead.

  -I, --inverse-multiple <count>
      secp256k1 work-size multiplier.

The helper never receives mnemonic words and never exports wallet files.
The Rust host reconstructs and CPU-verifies every matched private key or
Ed25519 seed before accepting it.)";

#endif
