// The standard's own names are not reported: Clauses 20 and 21, the
// assertion and coverage controls, the timing checks, `$root` and `$unit`.
module standard (input logic clk, input logic d, output logic q);
  int a, fd;
  real r;
  logic [7:0] mem [4];
  string s;

  typedef int word_t;
  $unit::word_t w;

  specify
    $setup(d, posedge clk, 1);
    $hold(posedge clk, d, 1);
    $setuphold(posedge clk, d, 1, 1);
    $recovery(posedge clk, d, 1);
    $removal(posedge clk, d, 1);
    $recrem(posedge clk, d, 1, 1);
    $skew(posedge clk, d, 1);
    $width(posedge clk, 1);
    $period(posedge clk, 1);
    $nochange(posedge clk, d, 0, 0);
  endspecify

  initial begin
    $display("%0d", $time);
    $write("%0d", $stime);
    $monitor("%m %b", d);
    $strobe("x");
    $fdisplay(fd, "x");
    fd = $fopen("f", "w");
    $fclose(fd);
    $readmemh("f", mem);
    $writememh("f", mem);
    s = $sformatf("%0d", a);
    $sformat(s, "%0d", a);
    a = $bits(d) + $clog2(8) + $countones(d) + $onehot(d) + $onehot0(d) + $isunknown(d);
    a = $size(mem) + $left(mem) + $right(mem) + $low(mem) + $high(mem) + $dimensions(mem);
    a = $urandom + $urandom_range(3, 1) + $random;
    r = $sqrt(2.0) + $pow(2.0, 3.0) + $ln(2.0) + $sin(1.0) + $hypot(1.0, 1.0);
    a = $rtoi(r) + $signed(d) + $unsigned(d);
    r = $itor(a) + $bitstoreal(64'd1) + $realtime;
    a = $test$plusargs("x") + $value$plusargs("x=%d", a);
    s = $typename(a);
    $assertoff;
    $assertcontrol(3);
    $coverage_control(0, 0, 0, "");
    $dumpfile("x.vcd");
    $dumpvars(0, standard);
    $timeformat(-9, 0, "ns", 8);
    $printtimescale;
    $info("x");
    $warning("x");
    $error("x");
    if (a == 0) $fatal(1, "x");
    $stacktrace;
    $system("ls");
    $stop;
    $exit;
    $finish;
    a = $root.standard.a;
  end

  assert property (@(posedge clk) $rose(d) |-> $stable(d) ##1 $fell(d) && $past(d) == $sampled(d));
  assert property (@(posedge clk) $changed(d) |-> $past(d, 2) == 1'b0);
endmodule
