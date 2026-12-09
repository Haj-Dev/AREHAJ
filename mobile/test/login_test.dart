import 'package:app/login/login.dart';
import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  testWidgets('submits valid credentials and shows success', (tester) async {
    LoginPayload? submitted;
    await tester.pumpWidget(
      MaterialApp(
        routes: {
          '/dashboard': (_) =>
              const Scaffold(body: Center(child: Text('Workflows'))),
        },
        home: LoginPage(
          onSubmit: (payload) async {
            submitted = payload;
          },
        ),
      ),
    );

    await tester.enterText(
      find.byKey(const Key('login-server-field')),
      'http://localhost:8080',
    );
    await tester.enterText(
      find.byKey(const Key('login-email-field')),
      'ada@example.com',
    );
    await tester.enterText(
      find.byKey(const Key('login-password-field')),
      'correct-password',
    );
    await tester.pump();
    final submitButton = tester.widget<FilledButton>(find.byType(FilledButton));
    expect(submitButton.onPressed, isNotNull);
    await tester.ensureVisible(find.byType(FilledButton));
    await tester.tap(find.byType(FilledButton));
    await tester.pumpAndSettle();

    expect(submitted?.email, 'ada@example.com');
    expect(submitted?.password, 'correct-password');
    expect(find.text('Workflows'), findsOneWidget);
  });

  testWidgets('shows an error when sign-in fails', (tester) async {
    await tester.pumpWidget(
      MaterialApp(
        home: LoginPage(
          onSubmit: (_) async => throw Exception('request failed'),
        ),
      ),
    );

    await tester.enterText(
      find.byKey(const Key('login-server-field')),
      'http://localhost:8080',
    );
    await tester.enterText(
      find.byKey(const Key('login-email-field')),
      'ada@example.com',
    );
    await tester.enterText(
      find.byKey(const Key('login-password-field')),
      'incorrect-password',
    );
    await tester.pump();
    await tester.ensureVisible(find.byType(FilledButton));
    await tester.tap(find.byType(FilledButton));
    await tester.pumpAndSettle();

    expect(
      find.text("Couldn't reach the server. Try again later."),
      findsOneWidget,
    );
  });
}
