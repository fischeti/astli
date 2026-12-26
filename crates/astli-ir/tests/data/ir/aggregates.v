module top (
  input wire [7:0] w,
  input wire [7:0] a,
  input wire [7:0] b,
  input wire [1:0] n,
  input wire c,
  output wire [8:0] members,
  output wire [7:0] by_name,
  output wire [7:0] by_order,
  output wire [8:0] by_default,
  output wire [11:0] by_index,
  output wire [7:0] by_place,
  output wire [3:0] looked_up,
  output wire [7:0] forward,
  output wire [7:0] reversed,
  output wire [7:0] nibbles,
  output wire [7:0] from_array,
  output wire [3:0] to_first,
  output wire [3:0] to_second,
  output wire [7:0] copied,
  output wire [7:0] chosen,
  output wire [15:0] repeated,
  output wire [7:0] cast
);
  wire [1:0] v5 = w[3:2];
  wire v6 = v5[n[0]];
  wire [2:0] v8 = w[6:4];
  wire v9 = v8[n[0]];
  wire [8:0] v10 = {w[7], w[6:4], w[1:0], w[2], v6, v9};
  wire [7:0] v14 = {c, a[6:4], a[3:0]};
  wire [7:0] v18 = {c, 3'h5, a[7:4]};
  wire [8:0] v24 = {a[2:0], 2'h3, 2'h3, 1'h1, 1'h1};
  wire [11:0] v28 = {4'h7, a[3:0], 4'h7};
  wire [7:0] v31 = {a[3:0], a[7:4]};
  wire [11:0] v32 = 12'h951;
  wire [4:0] v34_at = n * 5'd4;
  wire [3:0] v34 = v34_at < 5'd12 ? v32[v34_at[3:0] +: 4] : 4'bx;
  wire [7:0] v37 = {a[3:0], a[7:4]};
  wire [7:0] v46 = {a[0], a[1], a[2], a[3], a[4], a[5], a[6], a[7]};
  wire [7:0] v49 = {a[3:0], a[7:4]};
  wire [7:0] v52 = {b[3:0], b[7:4]};
  wire [7:0] v59 = c ? b : 8'hff;
  wire [2:0] v62 = {{3{c}}};
  wire [7:0] v64 = {a[1:0], v62, 3'h5};
  wire [15:0] v65 = {{2{v64}}};
  wire [7:0] v68 = {{4{a[3]}}, a[3:0]};
  wire [7:0] v71 = {5'h0, w[6:4]};
  wire [7:0] v72 = v68 + v71;
  assign members = v10;
  assign by_name = v14;
  assign by_order = v18;
  assign by_default = v24;
  assign by_index = v28;
  assign by_place = v31;
  assign looked_up = v34;
  assign forward = v37;
  assign reversed = v46;
  assign nibbles = v49;
  assign from_array = v52;
  assign to_first = a[7:4];
  assign to_second = a[3:0];
  assign copied = b;
  assign chosen = v59;
  assign repeated = v65;
  assign cast = v72;
endmodule
