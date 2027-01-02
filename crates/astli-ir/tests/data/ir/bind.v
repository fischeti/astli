module top (
  input wire [3:0] d,
  input wire v,
  output wire [3:0] q,
  output wire [5:0] q6
);
  wire [3:0] held;
  wire ok;
  wire [5:0] v4 = {2'h0, d};
  stage u_a (
    .d(d),
    .v(v),
    .q(q)
  );
  stage_1 u_b (
    .d(v4),
    .v(v),
    .q(q6)
  );
endmodule

module stage (
  input wire [3:0] d,
  input wire v,
  output wire [3:0] q
);
  wire [3:0] held;
  wire [3:0] tap;
  wire [3:0] more;
  wire ok;
  wire [3:0] \u_tap.data ;
  wire \u_tap.valid ;
  wire \u_tap.seen ;
  wire v6 = ok & v;
  wire v13 = \u_tap.valid  & \u_tap.data [0];
  assign held = d;
  assign ok = v;
  assign q = held;
  assign \u_tap.data  = held;
  assign \u_tap.valid  = ok;
  assign \u_tap.seen  = v13;
  monitor u_all (
    .data(held),
    .valid(v6),
    .seen(tap)
  );
  monitor u_generate (
    .data(held),
    .valid(ok),
    .seen(more)
  );
endmodule

module monitor (
  input wire [3:0] data,
  input wire valid,
  output wire [3:0] seen
);
  wire [3:0] v3 = valid ? data : 4'h0;
  assign seen = v3;
endmodule

module stage_1 (
  input wire [5:0] d,
  input wire v,
  output wire [5:0] q
);
  wire [5:0] held;
  wire [5:0] tap;
  wire [5:0] more;
  wire ok;
  wire [3:0] \u_tap.data ;
  wire \u_tap.valid ;
  wire \u_tap.seen ;
  wire v6 = ok & v;
  wire v13 = \u_tap.valid  & \u_tap.data [0];
  assign held = d;
  assign ok = v;
  assign q = held;
  assign \u_tap.data  = held[3:0];
  assign \u_tap.valid  = ok;
  assign \u_tap.seen  = v13;
  monitor_1 u_all (
    .data(held),
    .valid(v6),
    .seen(tap)
  );
  monitor_1 u_generate (
    .data(held),
    .valid(ok),
    .seen(more)
  );
endmodule

module monitor_1 (
  input wire [5:0] data,
  input wire valid,
  output wire [5:0] seen
);
  wire [5:0] v3 = valid ? data : 6'h0;
  assign seen = v3;
endmodule
