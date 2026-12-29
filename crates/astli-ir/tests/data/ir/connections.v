module top (
  input wire [7:0] a,
  input wire [3:0] s,
  input wire [7:0] e,
  input wire c,
  output wire [3:0] exact,
  output wire [3:0] narrow_part,
  output wire [3:0] split_high,
  output wire [3:0] split_low,
  output wire [7:0] extended,
  output wire [7:0] many,
  output wire [1:0] truncated,
  output wire [3:0] shared,
  output wire [7:0] swapped,
  output wire [7:0] each,
  output wire [7:0] implicit_y,
  output wire [3:0] listed_y,
  output wire [13:0] left_out,
  output wire [13:0] positions,
  output wire [27:0] written
);
  wire [7:0] b;
  wire [3:0] z;
  wire [7:0] y;
  wire [3:0] \u_convert.z ;
  wire [3:0] \u_default.z ;
  wire [7:0] v2 = a ^ 8'hf;
  wire [7:0] v6 = a + 8'h1;
  wire [3:0] v7 = v6[3:0];
  wire [7:0] v10 = {{4{s[3]}}, s};
  wire [7:0] v14 = {{4{\u_convert.z [3]}}, \u_convert.z };
  wire [7:0] v25 = {{4{s[3]}}, s};
  wire [15:0] v26 = {{2{v25}}};
  wire [1:0] v28 = {{2{c}}};
  wire [7:0] v34 = {e[3:0], e[7:4]};
  wire [3:0] v41 = {2'bx, 2'h0};
  wire [3:0] v47 = {2'bx, 2'h0};
  wire [3:0] v53 = {2'bx, 2'h0};
  wire [7:0] v54 = {{2{v53}}};
  assign b = v2;
  assign implicit_y = y;
  assign extended = v14;
  assign truncated = \u_default.z [1:0];
  child u_convert (
    .a(v7),
    .b(v10),
    .c(c),
    .y(exact),
    .z(\u_convert.z )
  );
  child u_default (
    .a(a[5:2]),
    .b(a),
    .c(1'h1),
    .y({narrow_part[3:2], narrow_part[1:0]}),
    .z(\u_default.z )
  );
  child_1 u_split (
    .a(a),
    .b(8'h0),
    .c(1'h0),
    .y({split_high, split_low})
  );
  child u_array [1:0] (
    .a(a),
    .b(v26),
    .c(v28),
    .y(many),
    .z({shared, z})
  );
  child_1 u_star (
    .a(a),
    .b(b),
    .c(c),
    .y(y)
  );
  inverter u_each [4:3] (
    .a(v34),
    .y({each[3:0], each[7:4]})
  );
  elements u_elements (
    .a(e),
    .y(swapped)
  );
  listed u_listed (
    .a(a[3:0]),
    .y(listed_y)
  );
  open u_left_out (
    .variable(2'h0),
    .cells(4'h0),
    .mixed(v41),
    .given(2'h2),
    .y(left_out)
  );
  open u_position (
    .variable(2'h0),
    .cells(4'h0),
    .mixed(v47),
    .given(2'h2),
    .y(positions)
  );
  open u_written [0:1] (
    .variable(4'h0),
    .cells(8'h0),
    .mixed(v54),
    .given(4'ha),
    .y({written[13:0], written[27:14]})
  );
endmodule

module child (
  input wire [3:0] a,
  input wire [7:0] b,
  input wire c,
  output wire [3:0] y,
  output wire [3:0] z
);
  wire [3:0] v3 = ~a;
  wire [3:0] v4 = c ? a : v3;
  assign y = v4;
  assign z = b[5:2];
endmodule

module child_1 (
  input wire [7:0] a,
  input wire [7:0] b,
  input wire c,
  output wire [7:0] y,
  output wire [3:0] z
);
  wire [7:0] v3 = ~a;
  wire [7:0] v4 = c ? a : v3;
  assign y = v4;
  assign z = b[5:2];
endmodule

module inverter (
  input wire [3:0] a,
  output wire [3:0] y
);
  wire [3:0] v1 = ~a;
  assign y = v1;
endmodule

module elements (
  input wire [7:0] a,
  output wire [7:0] y
);
  assign y[3:0] = a[7:4];
  assign y[7:4] = a[3:0];
endmodule

module listed (
  input wire [3:0] a,
  output wire [3:0] y
);
  wire [3:0] v1 = ~a;
  assign y = v1;
endmodule

module open (
  input wire [1:0] variable,
  input wire [3:0] cells,
  input wire [3:0] mixed,
  input wire [1:0] four,
  input wire [1:0] given,
  input wire [1:0] net,
  output wire [13:0] y
);
  wire [13:0] v7 = {net, given, four, mixed[3:2], mixed[1:0], cells[3:2], variable};
  assign y = v7;
endmodule
