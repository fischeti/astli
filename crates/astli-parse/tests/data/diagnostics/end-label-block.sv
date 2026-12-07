module t (input logic clk);
  always @(posedge clk) begin : bar
  end : foo
  always @(posedge clk) begin : ok
  end : ok
  always @(posedge clk) begin
  end : unnamed
  always @(posedge clk) begin end
  always @(posedge clk) begin : `NAME
  end : other
  always @(posedge clk) begin : bar
  end : `NAME
  always @(posedge clk) begin : esc
  end : \esc
  initial fork : f
  join : g
  initial fork : f
  join_any : g
  initial fork
  join_none : g
  initial begin : outer
    begin : inner
    end : outer
  end : inner

  for (genvar i = 0; i < 2; i++) begin : gen
  end : nope
  for (genvar i = 0; i < 2; i++) begin : gen
  end : gen
  for (genvar i = 0; i < 2; i++) begin
  end : gen
  if (1) begin : yes
  end else begin : no
  end : yes
  for (genvar i = 0; i < 2; i++) lbl: begin
  end : lbl
  for (genvar i = 0; i < 2; i++) lbl: begin
  end : other
  for (genvar i = 0; i < 2; i++) lbl: begin : own
  end : own
  initial lbl: begin
  end : lbl
  initial lbl: begin
  end : other
  initial lbl: fork
  join : other
  initial case (clk)
    1: begin
    end : lbl
  endcase
  initial lbl: if (clk) begin
  end : lbl
endmodule
