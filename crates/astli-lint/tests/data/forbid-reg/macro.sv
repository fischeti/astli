// A `reg` in a macro's argument is not reported, since the definition may
// paste it into a name rather than declare with it.
`define MAKE_TYPEDEFS(name, width) \
  typedef logic [width-1:0] name``_t; \
  typedef struct packed { name``_t data; } name``_req_t;

module macro;
  `MAKE_TYPEDEFS(reg, 8)
  reg_req_t req;
endmodule
