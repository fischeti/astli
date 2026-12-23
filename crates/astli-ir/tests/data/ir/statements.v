module top (
  input wire clk,
  input wire a,
  input wire b,
  input wire [7:0] x,
  input wire [7:0] y,
  input wire [3:0] s,
  output wire [7:0] temporary,
  output wire [7:0] scoped,
  output wire [7:0] sum,
  output wire [7:0] mixed,
  output wire [7:0] low,
  output wire [7:0] high,
  output wire [7:0] checked,
  output wire [7:0] shifted,
  output wire [8:0] carry,
  output wire [15:0] packed_o,
  output wire [23:0] elements,
  output wire [7:0] counted,
  output wire [7:0] undefined
);
  wire [7:0] w;
  wire [7:0] r;
  wire [7:0] v2 = x & y;
  wire [7:0] v6 = {x[7:1], b};
  wire v7 = ^v6;
  wire [3:0] v8 = {{4{v7}}};
  wire [3:0] v11 = a ? v8 : x[7:4];
  wire [7:0] v12 = {v11, x[3:1], b};
  wire [7:0] v13 = v12 ^ v2;
  wire [3:0] v14 = {x[3:1], b};
  wire [3:0] v15 = v2[7:4];
  wire [7:0] v16 = {v14, v15};
  wire [7:0] v19 = x + y;
  wire [7:0] v21 = v19 - 8'h3;
  wire [7:0] v24 = {{4{s[3]}}, s};
  wire [7:0] v25 = v21 ^ v24;
  wire [7:0] v29 = {4'h0, s};
  wire [7:0] v30 = x * v29;
  wire [15:0] v33 = {8'h0, v30};
  wire [15:0] v34 = v33 | 16'h101;
  wire [7:0] v35 = v34[7:0];
  wire [7:0] v38 = {6'h0, y[1:0]};
  wire [7:0] v39 = v35 << v38;
  wire [7:0] v42 = $signed(x) >>> 8'h2;
  wire [7:0] v45 = {{4{s[3]}}, s};
  wire [7:0] v47 = v45 | 8'h1;
  wire [7:0] v48 = $signed(v42) / $signed(v47);
  wire [7:0] v51 = x + 8'h1;
  wire [7:0] v54 = v51 - 8'h1;
  wire [7:0] v55 = a ? v54 : v51;
  wire [15:0] v58 = {8'h0, x};
  wire [15:0] v61 = {8'h0, y};
  wire [15:0] v62 = v58 * v61;
  wire [7:0] v63 = v62[15:8];
  wire [7:0] v64 = v62[7:0];
  wire [8:0] v67 = {1'h0, x};
  wire [8:0] v70 = {1'h0, y};
  wire [8:0] v71 = v67 + v70;
  wire v72 = v71[8];
  wire [7:0] v73 = v71[7:0];
  wire [8:0] v74 = {v72, v73};
  wire [2:0] v79 = a ? y[2:0] : 3'h0;
  wire v81 = ~x[1];
  wire [5:0] v84 = {a, v79, x[3:2]};
  wire [7:0] v85 = {a, v79, x[3:0]};
  wire [7:0] v86 = {v84, v81, x[0]};
  wire [15:0] v87 = {v85, v86};
  wire [7:0] v88 = {a, v79, x[3:0]};
  wire [7:0] v89 = {v84, v81, x[0]};
  wire [23:0] v94 = {x[7:4], y[7:4], y, x};
  wire [7:0] v98 = b ? y : 8'bx;
  wire v104 = a ? b : x[0];
  wire [7:0] v105 = {x[7:1], v104};
  assign temporary = v13;
  assign scoped = v16;
  assign sum = v25;
  assign mixed = v39;
  assign shifted = v48;
  assign counted = v55;
  assign low = v64;
  assign high = v63;
  assign carry = v74;
  assign packed_o = v87;
  assign w = v88;
  assign r = v89;
  assign elements = v94;
  assign undefined = v98;
  reg [7:0] r14;
  always @(posedge clk)
    r14 <= v105;
  assign checked = r14;
endmodule
