// Typedefs alone mean something only in the compilation unit a filelist
// puts them in: a header named as a source, or a package without its
// `package`.
typedef logic [7:0] byte_t;
typedef struct packed {
  byte_t data;
  logic  valid;
} beat_t;
